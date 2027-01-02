use std::collections::HashMap;
use std::fs;
use std::sync::Mutex as Quick;

use axum::extract::{Path as Part, Query};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use contracts::Choose;
use domain::{Found, Id, WorkKind};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::vault::{Lock, Vault};

type Asks = Arc<Quick<Vec<String>>>;

fn copy(provider: Provider, external_id: &str, title: &str) -> Found {
    Found {
        kind: WorkKind::Game,
        provider,
        external_id: external_id.into(),
        title: title.into(),
        relative_path: format!("{}-{external_id}", provider.as_str()),
    }
}

/// All five sites on one address.
async fn stand_in() -> (FactSites, Asks) {
    let asks = Asks::default();
    let note = |what: &'static str| {
        let asks = asks.clone();
        move |more: &str| asks.lock().unwrap().push(format!("{what} {more}"))
    };
    let gog_game = {
        let note = note("gog");
        async move |Part(id): Part<String>| {
            note(&id);
            if id == "9" {
                return Ok(Json(json!({
                    "description": "Mars.",
                    "_links": {"isIncludedInGames": [{"id": 11}, {"id": 10}]},
                    "_embedded": {"product": {"title": "Mars 3"}}})));
            }
            if id != "7" {
                return Err(StatusCode::NOT_FOUND);
            }
            Ok(Json(json!({
                "description": "<b>Rob</b>ert &amp; Joey.<br><br>Union\n City.",
                "_embedded": {
                    "product": {"title": "Steel Sky (1994)", "gogReleaseDate": "2008-12-18T05:00:00+01:00",
                        "globalReleaseDate": "1994-04-11T00:00:00+02:00"},
                    "developers": [{"name": "Harbor Games"}], "publishers": [{"name": "Pier"}],
                    "tags": [{"name": "Sci-fi", "level": 3}, {"name": "Adventure", "level": 1}],
                    "features": [{"name": "Cloud saves"}, {"name": "Single-player"}],
                    "esrbRating": {"category": {"name": "Teen", "id": 17}}, "pegiRating": null}})))
        }
    };
    let catalog = async || {
        Json(json!({"products": [
            {"id": "8", "reviewsRating": 10, "reviewsCount": 5},
            {"id": "11", "title": "Mars Collection", "reviewsRating": 20, "reviewsCount": 50},
            {"id": "12", "title": "Mars 3", "reviewsRating": 30, "reviewsCount": 50},
            {"id": "10", "title": "MARS 3", "reviewsRating": 35, "reviewsCount": 565},
            {"id": "7", "reviewsRating": 43, "reviewsCount": 9663}]}))
    };
    let tags = async || {
        Json(
            json!({"response": {"tags": [{"tagid": 1, "name": "Singleplayer"},
            {"tagid": 2, "name": "FPS"}, {"tagid": 3, "name": "Horror"}]}}),
        )
    };
    let details = {
        let note = note("steam");
        async move |Query(query): Query<HashMap<String, String>>| {
            let input: Value = serde_json::from_str(&query["input_json"]).unwrap();
            note(&input["ids"].to_string());
            Json(json!({"response": {"store_items": [
                {"appid": 0, "success": 15},
                {"appid": 20, "success": 1, "basic_info": {"short_description": "Demons.",
                    "developers": [{"name": "Mars"}]},
                    "tagids": [1, 3, 9, 2], "categories": {"supported_player_categoryids": [2, 1]},
                    "release": {"steam_release_date": 1_186_124_400, "original_release_date": 1_091_516_400},
                    "reviews": {"summary_filtered": {"review_count": 8555, "percent_positive": 89}},
                    "game_rating": {"rating": "m", "agency": 1}}]}}))
        }
    };
    let token = async |body: String| {
        if body.contains("client_id=me&client_secret=right&") {
            Ok(Json(
                json!({"access_token": "pass", "expires_in": 5_000_000}),
            ))
        } else {
            Err(StatusCode::BAD_REQUEST)
        }
    };
    let igdb = {
        let note = note("igdb");
        async move |Part(what): Part<String>, headers: HeaderMap, body: String| {
            assert_eq!(headers["client-id"], "me");
            assert_eq!(headers["authorization"], "Bearer pass");
            let asked = body.split_once(';').unwrap().1;
            note(&format!("{what}{asked}"));
            let game = json!({"id": 1, "name": "Lantern", "summary": "Light.",
                "first_release_date": 1_091_516_400, "genres": [{"id": 5, "name": "Puzzle"}],
                "aggregated_rating": 87.4, "aggregated_rating_count": 12,
                "involved_companies": [
                    {"company": {"name": "Pier"}, "developer": false, "publisher": true},
                    {"company": {"name": "Lamp"}, "developer": true, "publisher": false}],
                "game_modes": [{"name": "Co-operative"}]});
            Json(match what.as_str() {
                "external_games" if body.contains("external_game_source = 1 ") => {
                    json!([{"id": 9, "uid": "20", "game": game}, {"id": 10, "uid": "20"}])
                }
                "external_games" => json!([]),
                _ if body.contains("Lantern") => json!([game, {"id": 2, "name": "Lantern 2"}]),
                // Nobody can tell these apart.
                _ => json!([{"id": 3, "name": "Steel Sky"}, {"id": 4, "name": "Steel Sky"}]),
            })
        }
    };
    let the_games_db = {
        let note = note("tgdb");
        async move |Part(what): Part<String>, Query(query): Query<HashMap<String, String>>| {
            if query["apikey"] != "right" {
                return Err(StatusCode::FORBIDDEN);
            }
            let name = query.get("name").cloned().unwrap_or_default();
            note(&format!("{what} {name}"));
            let named = |id: &str, name: &str| json!({id: {"id": 1, "name": name}});
            let games = json!([{"id": 1, "game_title": name, "release_date": "2004-08-03",
                "platform": 1, "players": 4, "overview": "Light.", "rating": "T - Teen",
                "developers": [5], "publishers": null, "genres": [8, 99]}]);
            Ok(Json(json!({"code": 200, "data": match what.as_str() {
                "Genres" => json!({"count": 1, "genres": named("8", "Shooter")}),
                "Developers" => json!({"count": 1, "developers": named("5", "Lamp")}),
                "Publishers" => json!({"count": 1, "publishers": named("6", "Pier")}),
                _ if name == "Lantern" => json!({"count": 1, "games": games}),
                _ => json!({"count": 0, "games": []}),
            }})))
        }
    };
    let router = Router::new()
        .route("/gog/{id}", get(gog_game))
        .route("/catalog", get(catalog))
        .route("/tags", get(tags))
        .route("/details", get(details))
        .route("/token", post(token))
        .route("/igdb/{what}", post(igdb))
        .route("/tgdb/{*what}", get(the_games_db));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let sites = FactSites {
        gog_games: format!("{address}/gog"),
        gog_catalog: format!("{address}/catalog"),
        steam_details: format!("{address}/details"),
        steam_tags: format!("{address}/tags"),
        igdb_token: format!("{address}/token"),
        igdb: format!("{address}/igdb"),
        the_games_db: format!("{address}/tgdb"),
    };
    (sites, asks)
}

struct Room {
    data: PathBuf,
    library: Mutex<Library>,
    facts: Facts,
    log: Arc<Log>,
}

impl Room {
    async fn new(name: &str, sites: FactSites, found: &[Found]) -> Self {
        let name = format!("shelf-play-facts-{name}-{}", std::process::id());
        let data = std::env::temp_dir().join(name);
        fs::create_dir_all(&data).unwrap();
        let mut library = Library::open(&data).await.unwrap();
        library.first_profile().await.unwrap();
        let mut scan = library.begin_scan("games").await.unwrap();
        library.record(&mut scan, found).await.unwrap();
        library.finish_scan(scan).await.unwrap();
        let log = Arc::new(Log::open(&data));
        let vault = Arc::new(Vault::open(&data, Lock::default(), log.clone()));
        let keys = Arc::new(Keys::new(&data, vault, "", "", "", &sites));
        Self {
            facts: Facts::new(&data, sites, keys).unwrap(),
            library: Mutex::new(library),
            log,
            data,
        }
    }

    async fn look(&self) {
        self.facts.look(&self.library, &self.log).await;
    }

    fn choose(&self, stores: bool, scraper: Scraper) {
        let wanted = Choose {
            store_facts: Some(stores),
            scraper: Some(scraper),
            ..Choose::default()
        };
        choices::choose(&self.data, &wanted).unwrap();
    }

    async fn work(&self, provider: Provider, id: &str) -> Id {
        let mut library = self.library.lock().await;
        library.copy_of(provider, id).await.unwrap().unwrap().0
    }

    async fn about(&self, provider: Provider, id: &str) -> Option<About> {
        let work = self.work(provider, id).await;
        let mut library = self.library.lock().await;
        let detail = library.work(&work, &"owner".try_into().unwrap()).await;
        detail.unwrap().unwrap().1.about
    }

    fn end(self) {
        drop(self.library);
        let _ = fs::remove_dir_all(self.data);
    }
}

#[tokio::test]
async fn the_stores_say_what_they_know_without_a_key() {
    let (sites, asks) = stand_in().await;
    let games = [
        copy(Provider::Gog, "7", "Steel Sky"),
        copy(Provider::Gog, "8", "Gone"),
        copy(Provider::Gog, "9", "Mars 3"),
        copy(Provider::Steam, "20", "Doom"),
        copy(Provider::Steam, "21", "Unknown"),
        copy(Provider::File, "own", "Lantern"),
    ];
    let room = Room::new("stores", sites, &games).await;
    room.look().await;

    let steel = room.about(Provider::Gog, "7").await.unwrap();
    assert_eq!(
        steel.description.as_deref(),
        Some("Robert & Joey. Union City.")
    );
    assert_eq!(
        steel.year,
        Some(1994),
        "not the day on which GOG began to sell it"
    );
    assert_eq!(steel.genres, ["Adventure", "Sci-fi"]);
    assert_eq!(steel.modes, ["Single-player"]);
    assert_eq!(steel.age.as_deref(), Some("ESRB Teen"));
    assert_eq!(
        (steel.ratings[0].percent, steel.ratings[0].count),
        (86, 9663)
    );
    assert_eq!(steel.origins, [Origin::Gog]);

    // GOG rates the pack that it sells this game in.
    let mars = room.about(Provider::Gog, "9").await.unwrap();
    assert_eq!((mars.ratings[0].percent, mars.ratings[0].count), (70, 565));

    let doom = room.about(Provider::Steam, "20").await.unwrap();
    assert_eq!(doom.year, Some(2004));
    assert_eq!(doom.genres, ["Horror", "FPS"]);
    assert_eq!(doom.modes, ["Single-player", "Multi-player"]);
    assert_eq!(doom.age.as_deref(), Some("ESRB Mature 17+"));
    assert_eq!(doom.ratings[0].percent, 89);
    for (provider, id) in [
        (Provider::Gog, "8"),
        (Provider::Steam, "21"),
        (Provider::File, "own"),
    ] {
        assert_eq!(room.about(provider, id).await, None);
    }

    // Nobody is asked twice, unless the owner wants it.
    let count = asks.lock().unwrap().len();
    room.look().await;
    assert_eq!(asks.lock().unwrap().len(), count);
    let work = room.work(Provider::Gog, "7").await;
    room.library.lock().await.ask_again(&work).await.unwrap();
    room.look().await;
    assert_eq!(asks.lock().unwrap()[count..], ["gog 7"]);
    assert!(room.about(Provider::Gog, "7").await.is_some());

    // One title in both stores shows both ratings, and each copy keeps its own facts.
    let doom = room.work(Provider::Steam, "20").await;
    let journal = room.library.lock().await.merge(&work, &doom).await.unwrap();
    let both = room.about(Provider::Gog, "7").await.unwrap();
    assert_eq!(both.origins, [Origin::Gog, Origin::Steam]);
    assert_eq!(both.ratings.len(), 2);
    room.library.lock().await.undo_merge(journal).await.unwrap();
    assert_eq!(
        room.about(Provider::Steam, "20")
            .await
            .unwrap()
            .ratings
            .len(),
        1
    );
    room.end();
}

#[tokio::test]
async fn igdb_fills_the_gaps_once_the_owner_chose_it() {
    let (sites, asks) = stand_in().await;
    let games = [
        copy(Provider::Steam, "20", "Doom"),
        copy(Provider::File, "own", "Lantern"),
        copy(Provider::File, "two", "Steel Sky"),
    ];
    let room = Room::new("igdb", sites, &games).await;
    let key = |key: &str| {
        let keys = json!({ "igdb": key }).to_string();
        fs::write(room.data.join("keys.json"), keys).unwrap();
    };
    key("me:right");
    room.choose(false, Scraper::Off);
    room.look().await;
    assert!(asks.lock().unwrap().is_empty(), "nobody chose anyone");
    room.choose(false, Scraper::Igdb);
    for wrong in ["", "me", "me:wrong", "me:a&b=c"] {
        key(wrong);
        room.look().await;
    }
    assert!(asks.lock().unwrap().is_empty());
    key("me:right");
    room.look().await;
    let lantern = room.about(Provider::File, "own").await.unwrap();
    assert_eq!(lantern.developers, ["Lamp"]);
    assert_eq!(lantern.publishers, ["Pier"]);
    assert_eq!(lantern.modes, ["Co-op"]);
    assert_eq!(
        (lantern.ratings[0].percent, lantern.ratings[0].count),
        (87, 12)
    );
    assert_eq!(lantern.origins, [Origin::Igdb]);
    assert!(
        room.about(Provider::Steam, "20").await.is_some(),
        "by its number"
    );
    assert_eq!(
        room.about(Provider::File, "two").await,
        None,
        "two games fit"
    );

    // The stores come first.
    room.choose(true, Scraper::Igdb);
    room.look().await;
    let doom = room.about(Provider::Steam, "20").await.unwrap();
    assert_eq!(doom.description.as_deref(), Some("Demons."));
    assert_eq!(doom.origins, [Origin::Steam, Origin::Igdb]);
    let log = fs::read_dir(room.data.join("log")).unwrap().flatten();
    for file in log {
        let text = fs::read_to_string(file.path()).unwrap();
        assert!(
            !text.contains("right") && !text.contains("Lantern"),
            "{text}"
        );
    }
    room.end();
}

#[tokio::test]
async fn the_games_db_knows_games_by_their_titles() {
    let (sites, asks) = stand_in().await;
    let games = [
        copy(Provider::File, "own", "Lantern"),
        copy(Provider::File, "two", "Steel Sky"),
    ];
    let room = Room::new("tgdb", sites, &games).await;
    room.choose(false, Scraper::TheGamesDb);
    fs::write(room.data.join("keys.json"), r#"{"thegamesdb": "right"}"#).unwrap();
    room.look().await;
    let lantern = room.about(Provider::File, "own").await.unwrap();
    assert_eq!(lantern.year, Some(2004));
    assert_eq!(lantern.genres, ["Shooter"]);
    assert_eq!(lantern.developers, ["Lamp"]);
    assert_eq!(lantern.age.as_deref(), Some("ESRB Teen"));
    assert_eq!(room.about(Provider::File, "two").await, None);
    assert_eq!(asks.lock().unwrap().len(), 5, "the lists are read once");
    room.look().await;
    assert_eq!(asks.lock().unwrap().len(), 5);
    room.end();
}

#[test]
fn a_page_becomes_a_short_text() {
    assert_eq!(description(" <br> "), None);
    assert_eq!(description("a < b").as_deref(), Some("a < b"));
    assert_eq!(
        description("&amp;lt; <li>One</li><li>Two</li>").as_deref(),
        Some("&lt; One Two")
    );
    let shop = "<h2>Now</h2>Demons.<h2>You get</h2><ul><li>A soundtrack</li></ul>";
    assert_eq!(description(shop).as_deref(), Some("Now Demons."));
    let long = format!("Short. {}", "word ".repeat(300));
    assert_eq!(description(&long).as_deref(), Some("Short."));
    let endless = description(&"wörd ".repeat(300)).unwrap();
    assert!(endless.ends_with("wörd…") && endless.chars().count() <= DESCRIPTION);
}

/// Not part of the checks, because it asks the real stores:
/// `cargo test -p media-core real_stores -- --ignored --nocapture`
#[tokio::test]
#[ignore = "asks the real stores"]
async fn the_real_stores_still_answer_like_this() {
    let games = [
        copy(Provider::Gog, "1207658695", "Beneath a Steel Sky"),
        copy(Provider::Gog, "1492054092", "DOOM 3"),
        copy(
            Provider::Steam,
            "24790",
            "Command & Conquer 3 Tiberium Wars",
        ),
        copy(Provider::Steam, "208200", "DOOM 3"),
    ];
    let room = Room::new("real", FactSites::default(), &games).await;
    room.look().await;
    for game in &games {
        let about = room.about(game.provider, &game.external_id).await;
        println!("{}: {about:#?}", game.title);
        let about = about.unwrap();
        assert!(about.year.is_some() && !about.genres.is_empty() && !about.ratings.is_empty());
    }
    room.end();
}
