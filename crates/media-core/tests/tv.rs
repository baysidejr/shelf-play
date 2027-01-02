//! The real TV app on a real service, with sample games and a launcher that only takes notes.
//! Needs the pinned Godot, so `tools/check.sh` runs it.

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path as UrlPath, Query};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use broker::{Launcher, Started};
use desktop::{Disc, DiscDrive, Volume};
use futures_util::{SinkExt, StreamExt};
use library::{Installed, Library};
use media_core::{
    ClaudeSite, Computer, Connections, Drives, FactSites, FilmFolder, FilmSite, GogOptions,
    Options, PictureSites, SteamOptions, StoreSites, endpoint_file, run,
};
use packaging::Kind;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

mod claude;
mod collection;

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<String>>>);

impl Launcher for Recorder {
    async fn start(&self, copy: &Installed) -> Started {
        self.0.lock().unwrap().push(copy.external_id.clone());
        Started::HandedOff
    }
}

fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sample(file: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(checkout().join(file)).unwrap()).unwrap()
}

fn package(kind: Kind, id: &str, version: u32, document: &Value, folder: &Path) -> PathBuf {
    let path = folder.join(format!("{id}-{version}.{}", kind.extension()));
    packaging::write(
        kind,
        id,
        version,
        document,
        &[],
        File::create(&path).unwrap(),
    )
    .unwrap();
    path
}

/// Steel Sky has a remake in both stores, and a classic release that is not installed.
async fn fill(data: &Path) {
    let game = |id: &str, name: &str| {
        let folder = data.join("gog").join(name);
        fs::create_dir_all(&folder).unwrap();
        let info = json!({"gameId": id, "rootGameId": id, "name": name}).to_string();
        fs::write(folder.join(format!("goggame-{id}.info")), info).unwrap();
    };
    for (id, name) in [
        ("20", "Lantern"),
        ("21", "Steel Sky"),
        ("22", "Orbit"),
        ("23", "Tide"),
    ] {
        game(id, name);
    }
    let steam = data.join("steam/steamapps");
    fs::create_dir_all(steam.join("common/Steel")).unwrap();
    let manifest =
        r#""AppState" { "appid" "12" "name" "Steel" "StateFlags" "4" "installdir" "Steel" }"#;
    fs::write(steam.join("appmanifest_12.acf"), manifest).unwrap();
    // A drive that is not connected yet, with a game that has the name of another one.
    let orbit = data.join("unplugged/Games/Orbit");
    fs::create_dir_all(&orbit).unwrap();
    fs::write(orbit.join("orbit.exe"), "a program").unwrap();
    let disc = data.join("taken-out/VIDEO_TS");
    fs::create_dir_all(&disc).unwrap();
    fs::write(disc.join("VIDEO_TS.IFO"), "a disc").unwrap();
    let roots = json!([
        {"name": "gog", "path": data.join("gog"), "contents": "gog"},
        {"name": "steam", "path": data.join("steam"), "contents": "steam"},
        {"name": "films", "path": data.join("films"), "contents": "movies"},
    ]);
    fs::write(data.join("roots.json"), roots.to_string()).unwrap();
    fs::create_dir_all(data.join("films")).unwrap();
    let tool = json!({"program": std::env::current_exe().unwrap(), "arguments":
        ["--exact", "plays_makemkv", "--ignored", "--nocapture", "--"]});
    fs::write(data.join("backup.json"), tool.to_string()).unwrap();
    fs::write(data.join("player.json"), r#"{"program": "a player"}"#).unwrap();

    let mut library = Library::open(data).await.unwrap();
    let steel = "INSERT INTO works (id, kind, title, sort_title)
            VALUES ('steel-sky', 'game', 'Beneath a Steel Sky', 'beneath a steel sky');
        INSERT INTO editions VALUES ('steel-classic', 'steel-sky', 'Classic'),
            ('steel-remake', 'steel-sky', 'Remake');
        INSERT INTO sources (id, edition_id, work_id, provider, external_id) VALUES
            ('gog-classic', 'steel-classic', 'steel-sky', 'gog', '99'),
            ('gog-remake', 'steel-remake', 'steel-sky', 'gog', '21'),
            ('steam-remake', 'steel-remake', 'steel-sky', 'steam', '12');";
    sqlx::raw_sql(steel)
        .execute(library.database())
        .await
        .unwrap();
    let mut story = sample("stories/steel-story.json");
    let event = &mut story["chapters"][1]["events"][0];
    assert_eq!(event["id"], "freeware");
    event["editionId"] = "steel-classic".into();
    let first = package(Kind::History, "steel-story", 1, &story, data);
    library.publish(&first, None).await.unwrap();

    let inbox = data.join("inbox");
    fs::create_dir_all(&inbox).unwrap();
    story["title"] = "A second look".into();
    package(Kind::History, "steel-story", 2, &story, &inbox);
    package(
        Kind::Theme,
        "column",
        1,
        &sample("themes/column.theme.json"),
        &inbox,
    );
}

/// The service starts this instead of MakeMKV. Its own tests cover what can go wrong.
#[test]
#[ignore = "the test below starts it"]
fn plays_makemkv() {
    let arguments: Vec<String> = std::env::args().skip_while(|text| text != "--").collect();
    let has = |text: &str| arguments.iter().any(|argument| argument == text);
    if has("info") {
        println!("DRV:0,2,999,12,\"BD-RE\",\"HARBOR_LIGHTS\",\"E:\"");
        println!("TINFO:0,9,0,\"1:52:13\"");
    } else if has("mkv") {
        println!("PRGV:100,22283,65536");
        let film = Path::new(arguments.last().unwrap()).join("title_t00.mkv");
        fs::write(film, [0x1A, 0x45, 0xDF, 0xA3]).unwrap();
        // Long enough to look at the progress.
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Gets a game from GOG, a part every now and then.
#[test]
#[ignore = "a test below starts it"]
fn plays_gogdl() {
    let arguments: Vec<String> = std::env::args().skip_while(|text| text != "--").collect();
    let Some(task) = arguments.get(3) else {
        return;
    };
    if task == "auth" {
        fs::write(&arguments[2], "signed in").unwrap();
        println!("\n{}", json!({"access_token": "pass"}));
        return;
    }
    let place = arguments.iter().position(|argument| argument == "--path");
    let folder = Path::new(&arguments[place.unwrap() + 1]).join("Night Market");
    fs::create_dir_all(&folder).unwrap();
    for percent in [7, 64] {
        eprintln!("\n[PROGRESS] INFO: = Progress: {percent}.20 1/2, Running for: 00:00:01");
        std::thread::sleep(Duration::from_secs(4));
    }
    let info = json!({"gameId": arguments[4], "rootGameId": arguments[4], "name": "Night Market",
        "playTasks": [{"isPrimary": true, "type": "FileTask", "category": "game", "path": "market.exe"}]});
    fs::write(folder.join("market.exe"), "program").unwrap();
    let name = format!("goggame-{}.info", arguments[4]);
    fs::write(folder.join(name), info.to_string()).unwrap();
}

/// Gets a game from Steam, once the person said yes there.
#[test]
#[ignore = "a test below starts it"]
fn plays_steam() {
    let arguments: Vec<String> = std::env::args().skip_while(|text| text != "--").collect();
    let [_, folder, address] = arguments.as_slice() else {
        return;
    };
    assert_eq!(address, "steam://install/41");
    let games = Path::new(folder).join("steamapps");
    fs::create_dir_all(games.join("common/Quiet")).unwrap();
    // On a busy computer, the TV app takes a while to show that it is on its way.
    for (state, wait) in [(1026, 3), (4, 8)] {
        std::thread::sleep(Duration::from_secs(wait));
        let text = format!(
            r#""AppState" {{ "appid" "41" "name" "Quiet Signals" "StateFlags" "{state}"
                "installdir" "Quiet" "BytesToDownload" "200" "BytesDownloaded" "70" }}"#
        );
        fs::write(games.join("appmanifest_41.acf"), text).unwrap();
    }
}

/// Answers as the programs for Wi-Fi, Bluetooth and sound do.
#[test]
#[ignore = "a test below starts it"]
fn plays_the_connections() {
    let arguments = std::env::args().skip_while(|text| text != "--").skip(1);
    let asked = arguments.collect::<Vec<_>>().join(" ");
    // `--ignored` alone starts it as a test, with nothing to do.
    if asked.is_empty() {
        return;
    }
    let said = match &*asked {
        "nmcli -t -f TYPE,STATE device" => "wifi:connected\nethernet:unavailable",
        "nmcli -t -f TYPE,NAME connection" => "802-11-wireless:Home",
        "nmcli -t -f IN-USE,SIGNAL,SECURITY,SSID device wifi list" => {
            " :55:WPA2:Cafe\n*:80:WPA2:Home"
        }
        "bluetoothctl list" => "Controller 00:00:00:00:00:00 tv",
        "bluetoothctl devices" => {
            "Device 00:00:00:00:00:01 Pad\nDevice 00:00:00:00:00:02 Headphones"
        }
        "bluetoothctl devices Paired" | "bluetoothctl devices Connected" => {
            "Device 00:00:00:00:00:01 Pad"
        }
        "pactl get-default-sink" => "tv",
        "pactl --format=json list sinks" => {
            let output = |id: &str, name: &str| {
                let volume = json!({"mono": {"value_percent": "45%"}});
                json!({"name": id, "description": name, "mute": false, "volume": volume})
            };
            let all = json!([output("tv", "TV"), output("box", "Box")]);
            println!("\n{all}");
            // Before the test itself says more.
            std::process::exit(0);
        }
        _ => "",
    };
    println!("\n{said}");
    std::process::exit(0);
}

/// Takes the tasks for the computer, and notes them.
#[test]
#[ignore = "a test below starts it"]
fn plays_the_computer() {
    let mut arguments = std::env::args().skip_while(|text| text != "--").skip(1);
    // `--ignored` alone starts it as a test, with nothing to do.
    let Some(notes) = arguments.next() else {
        return;
    };
    let task: Vec<_> = arguments.collect();
    if task[0] != "show" {
        let before = fs::read_to_string(&notes).unwrap_or_default();
        fs::write(&notes, format!("{before}{}\n", task.join(" "))).unwrap();
    }
}

/// The service opens this instead of a store. It notes what it was asked to open.
#[test]
#[ignore = "the test below starts it"]
fn plays_a_store() {
    let arguments: Vec<String> = std::env::args().skip_while(|text| text != "--").collect();
    let after = |name: &str| {
        let place = arguments.iter().position(|argument| argument == name);
        place.map(|place| arguments[place + 1].clone())
    };
    // `--ignored` alone starts it as a test, with nothing to do.
    let Some(profile) = after("--profile").map(PathBuf::from) else {
        return;
    };
    if let Some(until) = after("--until") {
        println!("\n{until}?origin=client&code=good-code");
        return;
    }
    if after("--games").is_some() {
        let games = json!({"games": [{"id": "41", "title": "Quiet Signals"}, {"id": "12", "title": "Steel"}]});
        println!("\n{games}");
        return;
    }
    fs::create_dir_all(&profile).unwrap();
    let visit = [after("--store"), after("--item"), after("--page")];
    let visit: Vec<String> = visit.into_iter().flatten().collect();
    fs::write(profile.join("visit"), visit.join(" ")).unwrap();
    // As long as the service waits for a window that can't open, and a bit.
    std::thread::sleep(Duration::from_secs(2));
}

/// Both stores on one address, with prices of 2026-12-28 and pictures of the samples.
async fn plays_the_stores() -> StoreSites {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let games = |name: &str| {
        let all = sample("fixtures/stores.json")[name].to_string();
        serde_json::from_str::<Value>(&all.replace("STORE", &address)).unwrap()
    };
    let (gog, steam) = (games("gog"), games("steam"));
    let wanted = |query: &HashMap<String, String>, name: &str| {
        let words = query.get(name).cloned().unwrap_or_default();
        words.trim_start_matches("like:").to_lowercase()
    };
    let has = |game: &Value, name: &str, words: &str| {
        game[name].as_str().unwrap().to_lowercase().contains(words)
    };
    let catalog = async move |Query(query): Query<HashMap<String, String>>| {
        let words = wanted(&query, "query");
        let games = gog.as_array().unwrap().iter();
        let fits: Vec<&Value> = games.filter(|game| has(game, "title", &words)).collect();
        Json(json!({"pages": 1, "products": fits}))
    };
    let lists = {
        let steam = steam.clone();
        async move |Query(query): Query<HashMap<String, String>>| {
            let words = wanted(&query, "term");
            let games = steam.as_array().unwrap().iter();
            let fits = games.filter(|game| has(game, "name", &words)).map(|game| {
                let logo = format!("https://example.com/apps/{}/a.jpg", game["appid"]);
                json!({"name": game["name"], "logo": logo})
            });
            Json(json!({"items": fits.collect::<Vec<_>>()}))
        }
    };
    let details = async move || Json(json!({"response": {"store_items": steam}}));
    let picture = async |UrlPath(name): UrlPath<String>| {
        // GOG names a size after the name of the picture.
        let name = name.split(['_', '.']).next().unwrap().to_owned();
        let file = checkout().join(format!("fixtures/art/{name}.webp"));
        (
            [(header::CONTENT_TYPE, "image/webp")],
            fs::read(file).unwrap(),
        )
    };
    let router = Router::new()
        .route("/catalog", get(catalog))
        .route("/lists", get(lists))
        .route("/details", get(details))
        .route("/pictures/{name}", get(picture));
    tokio::spawn(async move { axum::serve(listener, router).await });
    StoreSites {
        gog_catalog: format!("{address}/catalog"),
        gog_pages: address.clone(),
        gog_cart: format!("{address}/cart"),
        gog_pictures: format!("{address}/pictures/"),
        steam_lists: format!("{address}/lists"),
        steam_details: format!("{address}/details"),
        steam_pages: address.clone(),
        steam_cart: format!("{address}/cart"),
        steam_pictures: format!("{address}/pictures/"),
    }
}

/// The Movie Database and Claude on one address. Each takes one key.
async fn plays_the_services(pictures: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let films = async |Query(query): Query<HashMap<String, String>>| {
        let is_good = query.get("api_key").is_some_and(|key| key == "film-key");
        if is_good {
            StatusCode::OK
        } else {
            StatusCode::UNAUTHORIZED
        }
    };
    let owned = async |headers: HeaderMap| {
        assert_eq!(headers["authorization"], "Bearer pass");
        let game = |id: u64, title: &str| json!({"id": id, "title": title});
        Json(json!({"totalPages": 1,
            "products": [game(21, "Steel Sky"), game(24, "Night Market"), game(25, "Rooftops")]}))
    };
    let models = async |headers: HeaderMap| {
        if claude::has_key(&headers) {
            StatusCode::OK
        } else {
            StatusCode::UNAUTHORIZED
        }
    };
    // GOG and Steam know Steel Sky, and IGDB knows no game at all.
    let pictures = pictures.to_owned();
    let game = async move |UrlPath(id): UrlPath<String>| {
        let art = match &*id {
            "21" => None,
            "24" => Some("harbor-art"),
            "25" => Some("orbit-art"),
            _ => return Err(StatusCode::NOT_FOUND),
        };
        if let Some(art) = art {
            let picture = json!({"href": format!("{pictures}{art}.png")});
            return Ok(Json(json!({"_links": {"boxArtImage": picture}})));
        }
        Ok(Json(json!({
            "description": "Robert Foster is an innocent outsider in a vast city where people live and work in tall
                towers, while the rich lie underground. Alone, save for a robot circuit board, he has to find out
                who had him brought there. All the social problems of Union City are coming to a boil. It is one
                person against the machine, and against time.<ul><li>A comic book</li></ul>",
            "_embedded": {
                "product": {"title": "Steel Sky", "globalReleaseDate": "1994-04-11T00:00:00+02:00"},
                "developers": [{"name": "Harbor Games"}], "publishers": [{"name": "Pier Software"}],
                "tags": [{"name": "Adventure", "level": 1}, {"name": "Sci-fi", "level": 2}],
                "features": [{"name": "Single-player"}]}})))
    };
    let ratings = async || {
        Json(json!({"products": [{"id": "21", "reviewsRating": 43, "reviewsCount": 9663}]}))
    };
    let steam = async || {
        Json(json!({"response": {"store_items": [{"appid": 12,
            "reviews": {"summary_filtered": {"review_count": 1200, "percent_positive": 91}}}]}}))
    };
    let router = Router::new()
        .route("/owned", get(owned))
        .route("/games/{id}", get(game))
        .route("/ratings", get(ratings))
        .route("/steam", get(steam))
        .route(
            "/tags",
            get(async || Json(json!({"response": {"tags": []}}))),
        )
        .route(
            "/token",
            post(async || Json(json!({"access_token": "pass"}))),
        )
        .route("/igdb/{what}", post(async || Json(json!([]))))
        .route("/configuration", get(films))
        .route("/v1/models", get(models))
        .route("/v1/messages", post(claude::messages));
    tokio::spawn(async move { axum::serve(listener, router).await });
    address
}

/// Stands in for Zaparoo: says what the numbered files in a folder hold, as soon as they appear.
async fn plays_zaparoo(listener: TcpListener, taps: PathBuf) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
    let mut number = 1;
    loop {
        let file = taps.join(format!("{number}.tap"));
        while !file.exists() {
            // The service hangs up on a reader that doesn't answer when nothing happened for a while.
            let heard = tokio::time::timeout(Duration::from_millis(10), socket.next()).await;
            if matches!(heard, Ok(Some(Ok(Message::Text(text)))) if text.as_str() == "ping") {
                socket.send(Message::text("pong")).await.unwrap();
            }
        }
        let method = fs::read_to_string(file).unwrap();
        let token = json!({"type": "ntag", "uid": "04a1b2c3", "text": "", "readerId": "r1",
            "scanTime": "2026-12-28T04:00:00Z"});
        let news = json!({"jsonrpc": "2.0", "method": method, "params": token});
        socket.send(Message::text(news.to_string())).await.unwrap();
        number += 1;
    }
}

/// Runs one part of `run_tv.gd`. Returns the folder of the library, and what was started.
async fn use_tv_app(part: &str) -> (PathBuf, Vec<String>) {
    let name = format!("tv-{part}-{}", std::process::id());
    let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&data).unwrap();
    fill(&data).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    fs::write(data.join("tags.json"), json!({ "port": port }).to_string()).unwrap();
    let zaparoo = tokio::spawn(plays_zaparoo(listener, data.join("taps")));
    let started = Recorder::default();
    let store_sites = plays_the_stores().await;
    let services = plays_the_services(&store_sites.gog_pictures).await;
    let mut repository = collection::Repository {
        is_ours: true,
        ..Default::default()
    };
    let tide = collection::timeline("Tide", "gog", "23", "How the water came in");
    let name = "timelines/tide-gog-23.json";
    repository.files.insert(name.into(), tide);
    let (_github, shared_site) = collection::plays_github(repository).await;
    let arguments = ["--exact", "plays_a_store", "--ignored", "--nocapture", "--"];
    let mut store_window = vec![std::env::current_exe().unwrap().into_os_string()];
    store_window.extend(arguments.map(Into::into));
    if part == "store" {
        // This one runs the Media Center system.
        let state = json!({"version": "0.1.7", "next": null, "before": "0.1.6"});
        fs::write(data.join("system.json"), state.to_string()).unwrap();
    }
    let arguments = ["--exact", "plays_the_computer", "--ignored", "--"];
    let mut control = vec![std::env::current_exe().unwrap().into_os_string()];
    control.extend(arguments.map(Into::into));
    control.push(data.join("tasks").into());
    let arguments = [
        "--exact",
        "plays_the_connections",
        "--ignored",
        "--nocapture",
        "--",
    ];
    let mut tools = vec![std::env::current_exe().unwrap().into_os_string()];
    tools.extend(arguments.map(Into::into));
    let arguments = ["--exact", "plays_gogdl", "--ignored", "--nocapture", "--"];
    let mut gogdl = vec![std::env::current_exe().unwrap().into_os_string()];
    gogdl.extend(arguments.map(Into::into));
    let owned = format!("{services}/owned");
    let arguments = ["--exact", "plays_steam", "--ignored", "--nocapture", "--"];
    let mut steam = vec![std::env::current_exe().unwrap().into_os_string()];
    steam.extend(arguments.map(Into::into));
    steam.push(data.join("steam").into());
    let computer = Computer {
        state: data.join("system.json"),
        control,
        connections: Connections::new(tools),
        // Turning it on takes a moment here, too.
        disc_tool: [
            "sh",
            "-c",
            "sleep 1; [ $0 = get ] && mkdir -p \"$2/lib\" || rm -r \"$2\"",
        ]
        .map(Into::into)
        .into(),
    };
    let service = tokio::spawn({
        let (data, started) = (data.clone(), started.clone());
        async move {
            let plugged = data.join("plugged");
            let drives = Drives::new(move || {
                let red = plugged.is_dir().then(|| Volume {
                    id: "volume-1".into(),
                    path: plugged.clone(),
                    name: "Red".into(),
                });
                red.into_iter().collect()
            });
            // A disc in the drive, once the test puts it there.
            let inserted = data.join("inserted");
            let drives = drives.with_discs(move || {
                vec![DiscDrive {
                    device: "E:".into(),
                    disc: inserted.is_dir().then(|| Disc {
                        path: inserted.clone(),
                        label: "HARBOR_LIGHTS".into(),
                    }),
                }]
            });
            let options = Options {
                drives,
                store_sites,
                film_site: FilmSite {
                    api: services.clone(),
                    pictures: services.clone(),
                },
                picture_sites: PictureSites::nobody(),
                fact_sites: FactSites {
                    gog_games: format!("{services}/games"),
                    gog_catalog: format!("{services}/ratings"),
                    steam_details: format!("{services}/steam"),
                    steam_tags: format!("{services}/tags"),
                    igdb_token: format!("{services}/token"),
                    igdb: format!("{services}/igdb"),
                    the_games_db: services.clone(),
                },
                claude_site: ClaudeSite(services),
                shared_site,
                store_window: Some(store_window),
                computer,
                gog: GogOptions {
                    program: Some(gogdl),
                    sign_in: "https://auth.example/auth".into(),
                    signed_in: "https://embed.example/done".into(),
                    owned,
                    folder: None,
                },
                films: FilmFolder(None),
                steam: SteamOptions {
                    folder: Some(data.join("steam")),
                    program: Some(steam),
                    ..SteamOptions::default()
                },
                ..Options::default()
            };
            run(&data, started, options).await
        }
    });
    while !endpoint_file(&data).exists() {
        assert!(!service.is_finished(), "the service stopped");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let godot = std::env::var("GODOT").expect("tools/check.sh sets GODOT");
    let mut command = Command::new(godot);
    command.arg("--path").arg(checkout().join("godot"));
    command.env("MEDIA_CORE", env!("CARGO_BIN_EXE_media-core"));
    let pictures = std::env::var("TV_PICTURES");
    if pictures.is_err() {
        command.arg("--headless");
    }
    command.args([
        "--audio-driver",
        "Dummy",
        "--script",
        "res://tests/run_tv.gd",
        "--",
    ]);
    command.arg(format!("--data={}", data.display()));
    command.arg(format!("--part={part}"));
    if let Ok(pictures) = pictures {
        command.arg(format!("--pictures={pictures}"));
    }
    let output = tokio::task::spawn_blocking(move || command.output().unwrap());
    let output = output.await.unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
    assert!(!text.contains("SCRIPT ERROR"), "{text}");

    service.abort();
    zaparoo.abort();
    let started = started.0.lock().unwrap().clone();
    (data, started)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Godot"]
async fn somebody_shops_on_the_tv() {
    let (data, _) = use_tv_app("store").await;
    let visit = fs::read_to_string(data.join("stores/gog/visit")).unwrap();
    assert!(
        visit.starts_with("gog 31 http") && visit.ends_with("/harbor-lights-2"),
        "{visit}"
    );
    assert!(!data.join("stores/steam").exists(), "it was forgotten");
    let tasks = fs::read_to_string(data.join("tasks")).unwrap();
    assert_eq!(
        tasks.lines().collect::<Vec<_>>(),
        [
            "suspend",
            "start --no-block media-center-update.service",
            "start --no-block media-center-go-back.service",
            "start media-center-remote@octo-cat.service",
        ]
    );
    let _ = fs::remove_dir_all(&data);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Godot"]
async fn somebody_uses_the_tv_app() {
    let (data, started) = use_tv_app("library").await;
    let ([games @ .., cartridge, disc, tag], 6) = (started.as_slice(), started.len()) else {
        panic!("{started:?}");
    };
    assert_eq!(games, ["12", "12", "21"]);
    assert_eq!(tag, "12");
    assert!(cartridge.starts_with("c-"), "{cartridge}");
    assert_eq!(disc.len(), 64, "{disc}");
    let themes: Value =
        serde_json::from_slice(&fs::read(data.join("appearance/themes.json")).unwrap()).unwrap();
    assert_eq!(themes["column"]["current"]["works"], true);
    let _ = fs::remove_dir_all(&data);
}
