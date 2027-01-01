//! A GOG account with games, from the sign-in to a game on the disk. The window and gogdl are stand-ins.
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
    Drives, FactSites, GogOptions, Options, PictureSites, ThisComputer, endpoint_file, run,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// Notes what it is asked, and makes a game that grows for a while. Number 3 never works.
const GOGDL: &str = r#"#!/bin/sh
echo "$*" >> "$ROOM/asked"
file="$2"
case "$3" in
auth)
  [ "$5" = good-code ] && echo signed-in > "$file"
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

struct Tv {
    address: String,
    token: String,
    client: reqwest::Client,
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
        let body = json!({"id": id, "task": task});
        let (status, answer) = self.ask(Method::POST, "gog", Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    }

    async fn until(&self, what: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..400 {
            let (_, view) = self.ask(Method::GET, "gog", None).await;
            if is_so(&view) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let (_, view) = self.ask(Method::GET, "gog", None).await;
        panic!("{what} did not happen: {view:#}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_comes_from_the_account_to_the_library() {
    let room = std::env::temp_dir().join(format!("shelf-play-gog-{}", std::process::id()));
    let data = room.join("library");
    fs::create_dir_all(&data).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let site = format!("http://{}/", listener.local_addr().unwrap());
    let router = Router::new().route("/", get(owned));
    tokio::spawn(async move { axum::serve(listener, router).await });
    let window = r#"echo "$*" > "$ROOM/window"; echo "https://embed.example/done?origin=client&code=good-code""#;
    let options = Options {
        drives: Drives::new(Vec::new),
        picture_sites: PictureSites::nobody(),
        fact_sites: FactSites {
            gog_games: site.clone(),
            gog_catalog: site.clone(),
            steam_details: site.clone(),
            steam_tags: site.clone(),
            igdb_token: site.clone(),
            igdb: site.clone(),
            the_games_db: site.clone(),
        },
        store_window: Some(program(room.join("window.sh"), window, &room)),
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
    };
    let hello = json!({"secret": endpoint["secret"], "version": 1});
    let (_, session) = tv.ask(Method::POST, "session", Some(hello)).await;
    tv.token = session["token"].as_str().unwrap().into();

    let (_, view) = tv.ask(Method::GET, "gog", None).await;
    assert_eq!(
        view,
        json!({"signedIn": false, "isCurrent": false, "games": []})
    );
    let (status, _) = tv.ask(Method::POST, "gog/sign-in", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let view = tv
        .until("the sign-in", |view| view["isCurrent"] == true)
        .await;
    let titles = view["games"].as_array().unwrap().iter();
    let titles: Vec<_> = titles.map(|game| game["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Another Tide", "Beneath a Steel Sky", "Zone"]);
    let asked = fs::read_to_string(room.join("window")).unwrap();
    assert!(
        asked.contains("--until https://embed.example/done"),
        "{asked}"
    );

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
    let is_there = |view: &Value| view["games"][2]["workId"].is_string();
    let view = tv.until("the title in the library", is_there).await;
    assert_eq!(view["games"][2]["installed"], true);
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

    let (status, _) = tv.ask(Method::DELETE, "gog/sign-in", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!data.join("gog/sign-in.json").exists());
    let body = json!({"id": "21", "task": "install"});
    let (status, _) = tv.ask(Method::POST, "gog", Some(body)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    service.abort();
    let _ = fs::remove_dir_all(room);
}
