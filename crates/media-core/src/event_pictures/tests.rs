use std::fs;
use std::sync::{Arc, Mutex as Quick};

use axum::extract::{Path as Part, Query};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect};
use axum::routing::get;
use axum::{Json, Router};
use contracts::{Choose, HistoryView};
use domain::{Found, Id, WorkKind};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;

/// The start of a JPEG picture. `name` makes each one different.
fn jpeg(name: &str, width: u16, height: u16) -> Vec<u8> {
    let mut picture = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8];
    picture.extend(height.to_be_bytes());
    picture.extend(width.to_be_bytes());
    picture.extend([3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1]);
    picture.extend(name.as_bytes());
    picture
}

/// Both stores and a news site on one address. It notes which pages and pictures it is asked for.
async fn stand_in() -> (PictureSites, Arc<Quick<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asks = Arc::new(Quick::new(Vec::new()));
    let gog = {
        let place = address.clone();
        async move |Part(id): Part<String>| {
            let link = |ids: &[&str]| {
                let href = |id| json!({"href": format!("{place}/gog/{id}?locale=en-US")});
                ids.iter().map(href).collect::<Vec<_>>()
            };
            let (title, day, more) = match id.as_str() {
                "7" => ("Lantern", "2016-08-31", link(&["8", "9", "10"])),
                "8" => ("Lantern: Undersea", "2017-11-17", link(&[])),
                "9" => ("Lantern Soundtrack", "2016-08-31", link(&[])),
                _ => return Err(StatusCode::NOT_FOUND),
            };
            let shot = json!({"_links": {"self": {"href": format!("{place}/art/shot{id}_{{formatter}}.jpg")}}});
            Ok(Json(json!({
                "_links": {"boxArtImage": {"href": format!("{place}/art/box{id}.jpg")},
                    "isRequiredByGames": more},
                "_embedded": {"screenshots": [shot],
                    "product": {"title": title, "globalReleaseDate": format!("{day}T00:00:00+01:00")}}})))
        }
    };
    let app = async |Query(query): Query<HashMap<String, String>>| {
        assert_eq!(query["appids"], "20");
        Json(json!({"20": {"success": true, "data": {"dlc": [21]}}}))
    };
    let details = async |Query(query): Query<HashMap<String, String>>| {
        let input: Value = serde_json::from_str(&query["input_json"]).unwrap();
        assert_eq!(input["ids"], json!([{"appid": 20}, {"appid": 21}]));
        let item = |id: u32, name: &str, date: i64| {
            json!({"appid": id, "name": name, "release": {"steam_release_date": date},
                "assets": {"asset_url_format": format!("{id}-${{FILENAME}}?t=1"), "main_capsule": "wide.jpg"},
                "screenshots": {"all_ages_screenshots": [{"filename": format!("{id}-shot.jpg?t=1")}]}})
        };
        let items = [
            item(21, "Mars - Phobos", 1_510_909_200),
            item(20, "Mars", 1_472_661_927),
        ];
        Json(json!({"response": {"store_items": items}}))
    };
    let news = {
        let asks = asks.clone();
        async move |Part(name): Part<String>| {
            asks.lock().unwrap().push(name.clone());
            let picture = match name.as_str() {
                "moved" => return Redirect::permanent("/news/studio").into_response(),
                "gone" => return StatusCode::NOT_FOUND.into_response(),
                "plain" => return Html("<p>No picture here.").into_response(),
                "sign" => "/art/site-logo.jpg",
                "advert" => "/art/str_generic_post.jpg",
                "small" => "/art/small.jpg",
                "text" => "/art/text",
                _ => "/art/studio.jpg",
            };
            let head = format!("<head><meta property=\"og:image\" content=\"{picture}\">");
            Html(head).into_response()
        }
    };
    let art = {
        let asks = asks.clone();
        async move |Part(name): Part<String>| {
            asks.lock().unwrap().push(name.clone());
            let bytes = match name.as_str() {
                "small.jpg" => jpeg(&name, 240, 180),
                "text" => b"no picture".to_vec(),
                _ => jpeg(&name, 800, 450),
            };
            ([(header::CONTENT_TYPE, "image/jpeg")], bytes)
        }
    };
    let router = Router::new()
        .route("/gog/{id}", get(gog))
        .route("/app", get(app))
        .route("/details", get(details))
        .route("/news/{name}", get(news))
        .route("/art/{name}", get(art));
    tokio::spawn(async move { axum::serve(listener, router).await });
    let sites = PictureSites {
        gog_games: format!("{address}/gog"),
        steam_apps: format!("{address}/app"),
        steam_details: format!("{address}/details"),
        steam_pictures: format!("{address}/art/"),
        pages: Reach::StandIn(address),
    };
    (sites, asks)
}

struct Room {
    data: PathBuf,
    library: Mutex<Library>,
    pictures: EventPictures,
    work: Id,
}

impl Room {
    /// Events are `(date, category, page)`.
    async fn new(
        name: &str,
        sites: PictureSites,
        copy: (Provider, &str),
        events: &[(&str, &str, String)],
    ) -> Self {
        let name = format!("shelf-play-event-pictures-{name}-{}", std::process::id());
        let data = std::env::temp_dir().join(name);
        fs::create_dir_all(&data).unwrap();
        let mut library = Library::open(&data).await.unwrap();
        library.first_profile().await.unwrap();
        let mut scan = library.begin_scan("games").await.unwrap();
        let found = Found {
            kind: WorkKind::Game,
            provider: copy.0,
            external_id: copy.1.into(),
            title: "Lantern".into(),
            relative_path: "lantern".into(),
        };
        library.record(&mut scan, &[found]).await.unwrap();
        library.finish_scan(scan).await.unwrap();
        let work = library.store_games().await.unwrap().remove(0).work;
        let events: Vec<_> = events
            .iter()
            .enumerate()
            .map(|(index, (date, category, page))| {
                let precision = ["year", "month", "day"][date.split('-').count() - 1];
                json!({"id": format!("e{index}"), "title": "The Undersea", "date": date,
                    "precision": precision, "displayDate": date, "approximate": false,
                    "category": category, "featured": false, "summary": "Something happened.",
                    "body": "It was a long day.", "artifacts": [],
                    "sources": [{"label": "A page", "url": page}]})
            })
            .collect();
        let story = json!({"schemaVersion": 1, "id": "lantern-history", "workId": work,
            "title": "Lantern", "introduction": "Light.",
            "chapters": [{"id": "all", "title": "All", "events": events}]});
        let story = serde_json::from_value(story).unwrap();
        library.publish_story(&story, None).await.unwrap();
        Self {
            pictures: EventPictures::new(&data, sites).unwrap(),
            library: Mutex::new(library),
            data,
            work,
        }
    }

    async fn look(&self) -> usize {
        self.pictures.look(&self.library).await.unwrap()
    }

    async fn view(&self) -> HistoryView {
        let mut library = self.library.lock().await;
        let profile = library.first_profile().await.unwrap();
        let reading = library.history_of(&self.work, &profile).await.unwrap();
        reading.unwrap().view
    }

    /// The credit for the picture of each event, and `-` for an event without one.
    async fn credits(&self) -> Vec<String> {
        let view = self.view().await;
        let events = (0..view.event_count).map(|index| {
            let id = Id::try_from(format!("e{index}")).unwrap();
            let picture = view.pictures.get(&id);
            picture.map_or("-".into(), |picture| picture.credit.clone())
        });
        events.collect()
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.data);
    }
}

#[tokio::test]
async fn every_event_gets_the_closest_picture() {
    let (sites, asks) = stand_in().await;
    let page = |name: &str| format!("https://www.news.example/news/{name}");
    let events = [
        ("2005", "development", page("moved")),
        ("2006", "release", page("studio")),
        ("2007", "community", page("studio")),
        ("2016-08-31", "remaster", page("small")),
        ("2017-11", "expansion", page("plain")),
        ("2019", "patch", page("gone")),
        ("2020", "award", page("sign")),
        ("2020", "award", page("advert")),
        ("2021", "award", page("text")),
    ];
    let room = Room::new("gog", sites, (Provider::Gog, "7"), &events).await;
    assert_eq!(room.look().await, 5);
    let host = "Picture: news.example";
    let expected = [
        host,
        "-", // The TV shows the cover.
        "Screenshot from GOG",
        "Box art from GOG",
        "Box art from GOG", // Its text names the expansion.
        "Screenshot from GOG",
        "-", // Nothing is left, and the picture on its page is the sign of the site.
        "-",
        "-",
    ];
    assert_eq!(room.credits().await, expected);
    let asked = asks.lock().unwrap().clone();
    let times = |name: &str| asked.iter().filter(|one| *one == name).count();
    assert_eq!(times("studio.jpg"), 1);
    assert_eq!(times("site-logo.jpg"), 0);
    assert_eq!(times("shot7_1600.jpg"), 1);

    // The library has copies, and nobody is asked again so soon.
    let view = room.view().await;
    for picture in view.pictures.values() {
        let library = &mut *room.library.lock().await;
        library.picture(&picture.asset_id).await.unwrap();
    }
    assert_eq!(room.look().await, 0);
    assert_eq!(asks.lock().unwrap().len(), asked.len());
    // What gets shared is the history alone.
    let mut library = room.library.lock().await;
    let id = Id::try_from("lantern-history".to_owned()).unwrap();
    let story = library.story(&id, 1).await.unwrap();
    let story = serde_json::to_string(&story).unwrap();
    assert!(!story.contains("Screenshot from") && !story.contains("/art/"));
}

#[tokio::test]
async fn steam_and_the_choice_of_the_owner() {
    let (sites, asks) = stand_in().await;
    let page = "https://news.example/news/plain".to_owned();
    let events = [
        ("2016-08-31", "remaster", page.clone()),
        ("2017-11-17", "expansion", page.clone()),
        ("2017", "community", page.clone()),
        ("2018", "community", page),
    ];
    let room = Room::new("steam", sites, (Provider::Steam, "20"), &events).await;
    let choose = |on| {
        let wanted = Choose {
            timeline_pictures: Some(on),
            ..Choose::default()
        };
        choices::choose(&room.data, &wanted).unwrap();
    };
    choose(false);
    assert_eq!(room.look().await, 0);
    assert!(asks.lock().unwrap().is_empty());
    choose(true);
    assert_eq!(room.look().await, 4);
    let art = "Artwork from Steam";
    let shot = "Screenshot from Steam";
    assert_eq!(room.credits().await, [art, art, shot, shot]);
}

#[tokio::test]
async fn nothing_is_settled_while_offline() {
    let nobody = PictureSites {
        pages: Reach::StandIn("http://127.0.0.1:9".into()),
        ..PictureSites::nobody()
    };
    let page = "https://news.example/news".to_owned();
    let room = Room::new(
        "offline",
        nobody,
        (Provider::Gog, "lantern"),
        &[("2005", "award", page)],
    )
    .await;
    assert_eq!(room.look().await, 0);
    let histories = room.library.lock().await.illustrated(FRESH).await.unwrap();
    assert!(histories[0].done.is_empty());
}

/// Asks the real stores about the game with the first shared timelines: `cargo test -p media-core --lib real_event -- --ignored --nocapture`
#[tokio::test]
#[ignore = "asks the real stores"]
async fn real_event_pictures() {
    let sites = PictureSites {
        pages: Reach::Nowhere,
        ..PictureSites::default()
    };
    let page = "https://example.com/".to_owned();
    let events = [
        ("2006-06", "announcement", page.clone()),
        ("2016-08-31", "remaster", page.clone()),
        ("2017-11-17", "expansion", page.clone()),
        ("2019-05-09", "expansion", page.clone()),
        ("2021-12-03", "expansion", page),
    ];
    for (name, copy) in [
        ("real-gog", (Provider::Gog, "1196955511")),
        ("real-steam", (Provider::Steam, "475150")),
    ] {
        let room = Room::new(name, sites.clone(), copy, &events).await;
        assert_eq!(room.look().await, 5);
        println!("{:?}", room.credits().await);
        for picture in fs::read_dir(room.data.join("assets")).unwrap().flatten() {
            let copy =
                std::env::temp_dir().join(format!("{name}-{}.jpg", picture.file_name().display()));
            fs::copy(picture.path(), copy).unwrap();
        }
    }
}
