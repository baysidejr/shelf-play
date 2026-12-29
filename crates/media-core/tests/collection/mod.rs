//! Stands in for the shared timelines: the list, the files, and the part of GitHub that takes new ones.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use media_core::SharedSite;
use serde_json::{Value, json};
use tokio::net::TcpListener;

pub const KEY: &str = "github-key";

/// What a change to the repository was. Not every test looks at all of it.
#[derive(Default)]
#[allow(dead_code)]
pub struct Repository {
    /// Text by path, such as `timelines/orbit-steam-11.json`.
    pub files: BTreeMap<String, String>,
    /// Whether GitHub says that the key may change it.
    pub is_ours: bool,
    /// Whether the key is of the owner of the repository.
    pub is_owner: bool,
    /// The key is good, but it may change nothing.
    pub is_read_only: bool,
    /// The path and body of every write.
    pub writes: Vec<(String, Value)>,
}

pub type Shared = Arc<Mutex<Repository>>;

/// A small timeline as somebody shared it.
pub fn timeline(title: &str, store: &str, number: &str, about: &str) -> String {
    let event = |id: &str, date: &str| {
        json!({"id": id, "title": format!("Event {id}"), "date": date, "precision": "year",
            "displayDate": date, "approximate": false, "category": "release", "featured": true,
            "summary": "Something happened.", "body": "It happened, and people liked it.",
            "sources": [{"label": "A page", "url": "https://example.com/page"}]})
    };
    json!({"schemaVersion": 1, "game": {"title": title, store: [number]},
        "title": format!("{title} • {about}"), "introduction": "It begins.",
        "chapters": [{"id": "one", "title": "One", "events": [event("a", "1994"), event("b", "1995")]}]})
    .to_string()
}

fn list(files: &BTreeMap<String, String>) -> Value {
    let entries = files.iter().map(|(file, text)| {
        let game = &serde_json::from_str::<Value>(text).unwrap()["game"];
        json!({"file": file, "title": game["title"], "events": 2,
            "gog": game.get("gog").unwrap_or(&json!([])),
            "steam": game.get("steam").unwrap_or(&json!([])),
            "sha256": packaging::digest(text.as_bytes()).unwrap()})
    });
    json!({"schemaVersion": 1, "timelines": entries.collect::<Vec<_>>()})
}

async fn file(State(shared): State<Shared>, Path(path): Path<String>) -> Response {
    let shared = shared.lock().unwrap();
    if path == "index.json" {
        return axum::Json(list(&shared.files)).into_response();
    }
    match shared.files.get(&path) {
        Some(text) => text.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn api(
    State(shared): State<Shared>,
    method: Method,
    Path(path): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let key = headers.get(header::AUTHORIZATION);
    if key.is_none_or(|key| key != &format!("Bearer {KEY}")) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert!(headers.contains_key(header::USER_AGENT), "GitHub wants one");
    let mut shared = shared.lock().unwrap();
    if method != Method::GET && shared.is_read_only {
        return StatusCode::FORBIDDEN.into_response();
    }
    if method != Method::GET {
        let body = serde_json::from_slice(&body).unwrap();
        shared.writes.push((path.clone(), body));
    }
    let sha = |sha: &str| json!({"sha": sha, "html_url": "https://github.com/a/change"});
    let answer = match path.as_str() {
        "user" if shared.is_owner => json!({"login": "People", "id": 7}),
        "user" => json!({"login": "somebody", "id": 7}),
        "repos/people/timelines" => json!({"permissions": {"push": shared.is_ours}}),
        "repos/people/timelines/forks" => json!({"full_name": "somebody/timelines"}),
        "repos/people/timelines/pulls" => json!({"html_url": "https://github.com/a/request"}),
        _ if path.ends_with("/git/ref/heads/main") => json!({"object": {"sha": "last"}}),
        _ if path.ends_with("/git/commits/last") => json!({"tree": {"sha": "tree"}}),
        _ if path.ends_with("/git/trees/tree") => {
            let files = shared.files.keys().map(|path| json!({"path": path}));
            json!({"tree": files.collect::<Vec<_>>()})
        }
        _ if path.ends_with("/git/trees") => sha("new-tree"),
        _ if path.ends_with("/git/commits") => sha("new"),
        _ if path.ends_with("/git/refs") || path.ends_with("/merge-upstream") => json!({}),
        "repos/people/timelines/git/refs/heads/main" if shared.is_ours || shared.is_owner => {
            json!({})
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    axum::Json(answer).into_response()
}

pub async fn plays_github(repository: Repository) -> (Shared, SharedSite) {
    let shared = Arc::new(Mutex::new(repository));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new()
        .route("/files/{*path}", get(file))
        .route("/api/{*path}", any(api))
        .with_state(shared.clone());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let site = SharedSite {
        files: format!("{address}/files"),
        api: format!("{address}/api"),
        repository: "people/timelines".into(),
    };
    (shared, site)
}

/// Nobody answers there, so that no test asks the real one.
#[allow(dead_code)]
pub fn nobody() -> SharedSite {
    SharedSite {
        files: "http://127.0.0.1:9".into(),
        api: "http://127.0.0.1:9".into(),
        repository: "people/timelines".into(),
    }
}
