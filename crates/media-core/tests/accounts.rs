//! Accounts at GOG and Steam, from the sign-in to a game on the disk. The window, gogdl and Steam are stand-ins.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::Query;
use axum::http::HeaderMap;
use axum::routing::get;
use axum::{Json, Router};
use media_core::{
    Drives, FactSites, Failure, GogOptions, Lock, Options, PictureSites, SteamOptions, StoreSites,
    ThisComputer, endpoint_file, run,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// Notes what it is asked, and makes a game that grows for a while. Number 3 never works.
const GOGDL: &str = r#"#!/bin/sh
echo "$*" >> "$ROOM/asked"
file="$2"
case "$3" in
auth)
  [ "$5" = good-code ] && echo gog-pass > "$file"
  [ -f "$file" ] && echo '{"access_token": "pass", "refresh_token": "x"}' || echo '{"error": true}' ;;
download|repair)
  while [ "$1" != --path ]; do [ "$1" = download ] && id="$2"; [ "$1" = repair ] && id="$2"; shift; done
  [ "$id" = 3 ] && { echo '[TASK] ERROR: Not enough available disk space' >&2; exit 1; }
  mkdir -p "$2/Steel"; echo half > "$2/Steel/goggame-$id.info"
  echo '[PROGRESS] INFO: = Progress: 41.66 5/12, Running for: 00:00:01, ETA: 00:00:02' >&2
  while [ -f "$ROOM/slow" ]; do sleep 0.05; done
  echo "{\"gameId\": \"$id\", \"rootGameId\": \"$id\", \"name\": \"Beneath a Steel Sky\"}" > "$2/Steel/goggame-$id.info" ;;
esac
"#;

fn program(file: PathBuf, text: &str, room: &Path) -> Vec<std::ffi::OsString> {
    fs::write(&file, text.replace("$ROOM", &room.to_string_lossy())).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    // A program that is still open for writing can't start, and a shell only reads it.
    vec!["/bin/sh".into(), file.into()]
}

async fn owned(Query(asked): Query<Value>, headers: HeaderMap) -> Json<Value> {
    assert_eq!(headers["authorization"], "Bearer pass");
    assert_eq!(asked["mediaType"], "1");
    let product = |id: u64, title: &str| json!({"id": id, "title": title, "slug": "x"});
    Json(
        json!({"totalPages": 2, "products": match asked["page"].as_str() {
            Some("1") => vec![product(21, "Beneath a Steel Sky"), product(3, "Zone")],
            _ => vec![product(23, "Another Tide")],
        }}),
    )
}

/// Says which games somebody has at Steam, or that somebody signed in to GOG.
const WINDOW: &str = r#"#!/bin/sh
echo "$*" >> "$ROOM/window"
echo cookie-pass >> "$6/cookies"
case "$*" in
*--games*) cat "$ROOM/steam-says" ;;
*) echo "https://embed.example/done?origin=client&code=good-code" ;;
esac
"#;

/// Encrypts nothing, but nobody can read it at a glance.
const LOCK: &str = r#"#!/bin/sh
case "$1" in
encrypt) base64 | rev ;;
decrypt) rev | base64 -d ;;
esac
"#;

/// Whether a file that stays when the computer is off has this text.
fn is_readable(room: &Path, text: &str) -> bool {
    let mut grep = std::process::Command::new("grep");
    grep.args(["-rqF", "--exclude-dir=memory", "--exclude=*.sh", "-e", text]);
    grep.arg(room).status().unwrap().success()
}

/// Waits until both sign-ins are encrypted.
async fn until_locked(room: &Path, names: &[&str]) {
    let locked = room.join("library/locked");
    let is_there = |name: &&str| locked.join(format!("{name}.cred")).is_file();
    for _ in 0..200 {
        if names.iter().all(is_there) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not all of {names:?} are locked");
}

fn manifest(steam: &Path, state: u32) {
    let text = format!(
        r#""AppState" {{ "appid" "620" "name" "Portal 2" "StateFlags" "{state}" "installdir" "Portal 2"
            "BytesToDownload" "200" "BytesDownloaded" "50" }}"#
    );
    fs::create_dir_all(steam.join("steamapps/common/Portal 2")).unwrap();
    fs::write(steam.join("steamapps/appmanifest_620.acf"), text).unwrap();
}

/// Both stores know a cover for each game, and one picture serves for all.
fn details(site: &str) -> Router {
    let picture = format!("{site}pictures/box.png");
    let game = json!({"_links": {"boxArtImage": {"href": picture},
        "backgroundImage": {"href": "https://elsewhere.example/a.png"}}});
    let items = json!({"response": {"store_items": [{"appid": 620, "assets": {
        "asset_url_format": "steam/apps/620/${FILENAME}?t=1", "library_capsule": "cover.png"}}]}});
    let cover = || async {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/art");
        let first = fs::read_dir(file).unwrap().flatten().find(|file| {
            let name = file.file_name();
            name.to_string_lossy().ends_with(".webp")
        });
        let picture = fs::read(first.unwrap().path()).unwrap();
        ([("content-type", "image/webp")], picture)
    };
    Router::new()
        .route("/games/{id}", get(async move || Json(game)))
        .route("/steam", get(async move || Json(items)))
        .route("/pictures/{*name}", get(cover))
}

struct Tv {
    address: String,
    token: String,
    client: reqwest::Client,
    service: JoinHandle<Result<Option<()>, Failure>>,
}

impl Tv {
    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let url = format!("http://{}/v1/{path}", self.address);
        let mut request = self.client.request(method, url).bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let answer = request.send().await.unwrap();
        let status = answer.status();
        (status, answer.json().await.unwrap_or_default())
    }

    async fn tell(&self, id: &str, task: Value) {
        self.tell_store("gog", id, task).await;
    }

    async fn tell_store(&self, store: &str, id: &str, task: Value) {
        let body = json!({"store": store, "id": id, "task": task});
        let (status, answer) = self.ask(Method::POST, "accounts", Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    }

    async fn until(&self, what: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..400 {
            let (_, view) = self.ask(Method::GET, "accounts", None).await;
            if is_so(&view) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (_, view) = self.ask(Method::GET, "accounts", None).await;
        panic!("{what} did not happen: {view:#}");
    }

    /// The titles in the library, and which of them can start.
    async fn shelf(&self) -> Vec<(String, bool, bool)> {
        let (_, page) = self.ask(Method::GET, "library", None).await;
        let cards = page["cards"].as_array().unwrap().iter();
        cards
            .map(|card| {
                let title = card["title"].as_str().unwrap().to_owned();
                (title, card["available"] == true, card["artId"].is_string())
            })
            .collect()
    }

    async fn until_shelf(&self, titles: &[(&str, bool, bool)]) {
        let wanted = titles
            .iter()
            .map(|(title, here, art)| ((*title).to_owned(), *here, *art));
        let wanted: Vec<_> = wanted.collect();
        for _ in 0..400 {
            if self.shelf().await == wanted {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(self.shelf().await, wanted);
    }
}

/// A service with both accounts, which nobody signed in to yet.
async fn start(name: &str) -> (Tv, PathBuf) {
    let room = std::env::temp_dir().join(format!("shelf-play-{name}-{}", std::process::id()));
    let data = room.join("library");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(room.join("Steam/steamapps")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site = format!("http://{}/", listener.local_addr().unwrap());
    let router = details(&site).route("/", get(owned));
    tokio::spawn(async move { axum::serve(listener, router).await });
    let options = Options {
        drives: Drives::new(Vec::new),
        picture_sites: PictureSites::nobody(),
        fact_sites: FactSites {
            gog_games: format!("{site}games"),
            gog_catalog: site.clone(),
            steam_details: format!("{site}steam"),
            steam_tags: site.clone(),
            igdb_token: site.clone(),
            igdb: site.clone(),
            the_games_db: site.clone(),
        },
        store_sites: StoreSites {
            gog_pictures: format!("{site}pictures/"),
            steam_pictures: format!("{site}pictures/"),
            ..StoreSites::default()
        },
        lock: Lock {
            program: Some(program(room.join("lock.sh"), LOCK, &room)),
            memory: Some(room.join("memory")),
        },
        store_window: Some(program(room.join("window.sh"), WINDOW, &room)),
        steam: SteamOptions {
            folder: Some(room.join("Steam")),
            program: Some(program(
                room.join("steam.sh"),
                "echo \"$1\" >> \"$ROOM/steam-asked\"",
                &room,
            )),
            ..SteamOptions::default()
        },

        gog: GogOptions {
            program: Some(program(room.join("gogdl.sh"), GOGDL, &room)),
            sign_in: "https://auth.example/auth".into(),
            signed_in: "https://embed.example/done".into(),
            owned: site,
            folder: Some(room.join("Games/GOG")),
        },
        ..Options::default()
    };
    let service = tokio::spawn({
        let data = data.clone();
        async move {
            let computer = ThisComputer::new(&data, Drives::new(Vec::new));
            run(&data, computer, options).await
        }
    });
    while !endpoint_file(&data).exists() {
        assert!(!service.is_finished(), "the service stopped");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let endpoint: Value = serde_json::from_slice(&fs::read(endpoint_file(&data)).unwrap()).unwrap();
    let mut tv = Tv {
        address: endpoint["address"].as_str().unwrap().into(),
        token: String::new(),
        client: reqwest::Client::new(),
        service,
    };
    let hello = json!({"secret": endpoint["secret"], "version": 1});
    let (_, session) = tv.ask(Method::POST, "session", Some(hello)).await;
    tv.token = session["token"].as_str().unwrap().into();
    (tv, room)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_comes_from_gog_to_the_library() {
    let (tv, room) = start("gog").await;
    let data = room.join("library");

    let (_, view) = tv.ask(Method::GET, "accounts", None).await;
    assert_eq!(
        view["accounts"][0],
        json!({"store": "gog", "isSetUp": true, "signedIn": false, "isCurrent": false})
    );
    let (status, _) = tv.ask(Method::POST, "accounts/gog", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let view = tv
        .until("the sign-in", |view| {
            view["accounts"][0]["isCurrent"] == true
        })
        .await;
    let titles = view["games"].as_array().unwrap().iter();
    let titles: Vec<_> = titles.map(|game| game["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Another Tide", "Beneath a Steel Sky", "Zone"]);
    let asked = fs::read_to_string(room.join("window")).unwrap();
    assert!(
        asked.contains("--until https://embed.example/done"),
        "{asked}"
    );

    until_locked(&room, &["gog-sign-in", "gog-cookies"]).await;
    assert!(!is_readable(&room, "gog-pass") && !is_readable(&room, "cookie-pass"));
    let profile = data.join("stores/gog/cookies");
    assert_eq!(fs::read_to_string(profile).unwrap(), "cookie-pass\n");

    let all = [
        ("Another Tide", false, true),
        ("Beneath a Steel Sky", false, true),
        ("Zone", false, true),
    ];
    tv.until_shelf(&all).await;

    // Half a game is nowhere to be seen, and the next one waits.
    fs::write(room.join("slow"), "").unwrap();
    tv.tell("21", json!("install")).await;
    tv.tell("3", json!("install")).await;
    let view = tv
        .until("the progress", |view| view["games"][0]["percent"] == 41)
        .await;
    assert_eq!(view["games"][0]["state"], "running");
    assert_eq!(view["games"][0]["installed"], false);
    assert_eq!(view["games"][1]["state"], "waiting");
    fs::remove_file(room.join("slow")).unwrap();
    let view = tv
        .until("the end", |view| view["games"][0]["state"] == "failed")
        .await;
    assert_eq!(
        view["games"][0]["reason"],
        "There is not enough room for it."
    );
    let steel = room.join("Games/GOG/Steel");
    assert!(steel.join("goggame-21.info").is_file());
    let steel_here = [all[0], ("Beneath a Steel Sky", true, true), all[2]];
    tv.until_shelf(&steel_here).await;
    tv.tell("3", Value::Null).await;

    // Somebody takes it back in the middle.
    fs::write(room.join("slow"), "").unwrap();
    tv.tell("23", json!("install")).await;
    tv.until("the progress", |view| view["games"][0]["percent"] == 41)
        .await;
    tv.tell("23", Value::Null).await;
    let growing = room.join("Games/GOG/.media-center-downloads/23");
    for _ in 0..200 {
        if !growing.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!growing.exists(), "nothing of it is left");
    fs::remove_file(room.join("slow")).unwrap();

    tv.tell("21", json!("update")).await;
    tv.until("the update", |view| view["games"][0]["task"].is_null())
        .await;
    let asked = fs::read_to_string(room.join("asked")).unwrap();
    assert!(asked.contains("repair 21 --platform windows"), "{asked}");
    tv.tell("21", json!("remove")).await;
    tv.until("the removal", |view| view["games"][0]["task"].is_null())
        .await;
    assert!(!steel.exists());
    assert!(room.join("Games/GOG").is_dir());

    let (status, _) = tv.ask(Method::DELETE, "accounts/gog", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!data.join("gog/sign-in.json").exists());
    assert_eq!(fs::read_dir(data.join("locked")).unwrap().count(), 0);
    assert_eq!(tv.shelf().await, [], "nothing of the account is left");
    let body = json!({"store": "gog", "id": "21", "task": "install"});
    let (status, _) = tv.ask(Method::POST, "accounts", Some(body)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    tv.service.abort();
    let _ = fs::remove_dir_all(room);
}

#[tokio::test(flavor = "multi_thread")]
async fn steam_installs_a_game_of_the_account() {
    let (tv, room) = start("steam").await;
    let says = r#"{"games": [{"id": "620", "title": "Portal 2"}, {"id": "12", "title": "Steel"}]}"#;
    fs::write(room.join("steam-says"), says).unwrap();
    let (status, _) = tv.ask(Method::POST, "accounts/steam", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    // Steam says nothing about the second one's pictures.
    tv.until_shelf(&[("Portal 2", false, true), ("Steel", false, false)])
        .await;

    // It waits until the person answers Steam.
    tv.tell_store("steam", "620", json!("install")).await;
    let busy = async || tv.ask(Method::GET, "accounts?busy=true", None).await.1["games"].clone();
    assert_eq!(busy().await[0]["state"], "waiting");
    manifest(&room.join("Steam"), 1026);
    tv.until("the progress", |view| {
        view["games"][0]["state"] == "running" && view["games"][0]["percent"] == 25
    })
    .await;
    assert!(!tv.shelf().await[0].1, "half a game can't start");
    manifest(&room.join("Steam"), 4);
    tv.until_shelf(&[("Portal 2", true, true), ("Steel", false, false)])
        .await;
    assert_eq!(busy().await, json!([]));

    let body = json!({"store": "steam", "id": "620", "task": "update"});
    let (status, _) = tv.ask(Method::POST, "accounts", Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT, "Steam does that by itself");
    tv.tell_store("steam", "620", json!("remove")).await;
    let asked = fs::read_to_string(room.join("steam-asked")).unwrap();
    assert!(asked.starts_with("steam://install/620"), "{asked}");

    // What is installed stays without the account.
    let (status, _) = tv.ask(Method::DELETE, "accounts/steam", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    tv.until_shelf(&[("Portal 2", true, true)]).await;
    tv.service.abort();
    let _ = fs::remove_dir_all(room);
}
