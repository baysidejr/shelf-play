//! The service as the TV app sees it, with sample folders and a launcher that only takes notes.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use broker::{Launcher, Started};
use contracts::HomeResult;
use library::{Installed, Library};
use loopback::Endpoint;
use media_core::{
    ClaudeSite, DisplayPorts, Drives, FactSites, Failure, Options, PictureSites, ask_home,
    ask_to_quit, endpoint_file, run,
};
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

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

struct Tv {
    data: PathBuf,
    http: Client,
    base: String,
    token: String,
    started: Recorder,
    service: JoinHandle<Result<Option<()>, Failure>>,
}

impl Tv {
    /// Fills the data folder first, then starts the service on it.
    async fn new(name: &str, fill: impl AsyncFnOnce(&Path)) -> Self {
        Self::with(name, no_drives(), fill).await
    }

    async fn with(name: &str, options: Options, fill: impl AsyncFnOnce(&Path)) -> Self {
        let data =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        fill(&data).await;
        let started = Recorder::default();
        let service = tokio::spawn({
            let (data, started) = (data.clone(), started.clone());
            async move { run(&data, started, options).await }
        });
        let endpoint = loop {
            if let Ok(endpoint) = Endpoint::read(&endpoint_file(&data)) {
                break endpoint;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let http = Client::builder().no_proxy().build().unwrap();
        let base = format!("http://{}/v1", endpoint.address);
        let hello = json!({"secret": endpoint.secret, "version": 1});
        let session = http.post(format!("{base}/session")).json(&hello);
        let session: Value = session.send().await.unwrap().json().await.unwrap();
        let token = session["token"].as_str().unwrap().to_owned();
        Self {
            data,
            http,
            base,
            token,
            started,
            service,
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let request = self.http.request(method, format!("{}{path}", self.base));
        request.bearer_auth(&self.token)
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        answer(self.request(Method::GET, path)).await
    }

    async fn play(&self, key: &str, body: &Value) -> (StatusCode, Value) {
        let request = self
            .request(Method::POST, "/launches")
            .header("Idempotency-Key", key);
        answer(request.json(body)).await
    }

    /// Reads events until the shelves hold this many titles.
    async fn wait_for(&self, titles: usize) -> Vec<Value> {
        let start = self.get("/bootstrap").await.1;
        let (epoch, mut seq) = (
            start["epoch"].as_str().unwrap().to_owned(),
            start["seq"].clone(),
        );
        loop {
            let page = self.get("/library").await.1;
            let cards = page["cards"].as_array().unwrap().clone();
            if cards.len() == titles {
                return cards;
            }
            let news = self
                .get(&format!(
                    "/events?epoch={epoch}&after={}",
                    seq.as_str().unwrap()
                ))
                .await
                .1;
            assert_eq!(news["kind"], "events", "{news}");
            seq = news["seq"].clone();
        }
    }
}

/// Tests ask nobody on the internet about games.
fn silent_facts() -> FactSites {
    let nobody = "http://127.0.0.1:9".to_owned();
    FactSites {
        gog_games: nobody.clone(),
        gog_catalog: nobody.clone(),
        steam_details: nobody.clone(),
        steam_tags: nobody.clone(),
        igdb_token: nobody.clone(),
        igdb: nobody.clone(),
        the_games_db: nobody,
    }
}

/// The computer that runs the tests can have drives of its own.
fn no_drives() -> Options {
    Options {
        drives: Drives::new(Vec::new),
        display_ports: DisplayPorts::nobody(),
        shared_site: collection::nobody(),
        fact_sites: silent_facts(),
        picture_sites: PictureSites::nobody(),
        ..Options::default()
    }
}

impl Drop for Tv {
    fn drop(&mut self) {
        self.service.abort();
        // Windows can hold the database a little longer. A new run uses another directory.
        let _ = fs::remove_dir_all(&self.data);
    }
}

async fn answer(request: RequestBuilder) -> (StatusCode, Value) {
    let reply = request.send().await.unwrap();
    let status = reply.status();
    let bytes = reply.bytes().await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Steam has Lantern and Orbit. GOG has Steel Sky, and a copy of Lantern.
async fn two_stores(data: &Path) {
    for (id, name) in [("10", "Lantern"), ("11", "Orbit")] {
        let steam = data.join("steam/steamapps");
        fs::create_dir_all(steam.join("common").join(name)).unwrap();
        let text = format!(
            "\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"{name}\" \"StateFlags\" \"4\" \"installdir\" \"{name}\" }}"
        );
        write(&steam.join(format!("appmanifest_{id}.acf")), &text);
    }
    for (id, name) in [("20", "Lantern"), ("21", "Steel Sky")] {
        let info = json!({"gameId": id, "rootGameId": id, "name": name}).to_string();
        write(
            &data
                .join("gog")
                .join(name)
                .join(format!("goggame-{id}.info")),
            &info,
        );
    }
    let roots = json!([
        {"name": "steam", "path": data.join("steam"), "contents": "steam"},
        {"name": "gog", "path": data.join("gog"), "contents": "gog"},
        {"name": "unplugged", "path": data.join("nowhere"), "contents": "gog"},
    ]);
    write(&data.join("roots.json"), &roots.to_string());
}

/// AC-3, and AC-24 for the drive that is unplugged.
#[tokio::test]
async fn games_from_both_stores_reach_the_tv_and_start() {
    let tv = Tv::new("stores", two_stores).await;
    let cards = tv.wait_for(4).await;
    let titles: Vec<_> = cards
        .iter()
        .map(|card| card["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Lantern", "Lantern", "Orbit", "Steel Sky"]);
    for (filter, count) in [
        ("provider=gog", 2),
        ("provider=steam", 2),
        ("provider=disc,cartridge", 0),
        ("query=steel&available=true", 1),
        ("kind=movie", 0),
    ] {
        let page = tv.get(&format!("/library?{filter}")).await.1;
        assert_eq!(page["cards"].as_array().unwrap().len(), count, "{filter}");
    }
    let first = tv.get("/library?limit=3").await.1;
    let next = format!(
        "/library?limit=3&cursor={}",
        first["next"].as_str().unwrap()
    );
    let second = tv.get(&next).await.1;
    assert_eq!(
        (&second["cards"][0], &second["next"]),
        (&cards[3], &Value::Null)
    );

    let steel = json!({"workId": cards[3]["id"], "returnTo": {"route": "details", "role": "play", "workId": cards[3]["id"]}});
    let (status, receipt) = tv.play("a", &steel).await;
    assert_eq!(
        (status, &receipt["state"]),
        (StatusCode::ACCEPTED, &json!("handed_off"))
    );
    assert_eq!(tv.play("a", &steel).await.1, receipt);
    let path = format!("/launches/{}", receipt["id"].as_str().unwrap());
    assert_eq!(tv.get(&path).await.1["returnTo"], steel["returnTo"]);
    // A TV app that opens now comes back to the same place.
    assert_eq!(tv.get("/bootstrap").await.1["returnTo"], steel["returnTo"]);
    assert_eq!(*tv.started.0.lock().unwrap(), ["21"]);
    assert_eq!(tv.get("/recent").await.1[0]["title"], "Steel Sky");
    let (status, problem) = tv.play("a", &json!({"workId": cards[2]["id"]})).await;
    assert_eq!(
        (status, &problem["code"]),
        (StatusCode::CONFLICT, &json!("KEY_REUSED"))
    );
}

#[tokio::test]
async fn a_game_on_both_stores_offers_both_copies() {
    let tv = Tv::new("dual", async |data| {
        let mut library = Library::open(data).await.unwrap();
        let fill = "INSERT INTO works (id, kind, title, sort_title) VALUES ('lantern', 'game', 'Lantern', 'lantern');
            INSERT INTO editions VALUES ('e', 'lantern', 'Lantern');
            INSERT INTO sources (id, edition_id, work_id, provider, external_id) VALUES
                ('gog-l', 'e', 'lantern', 'gog', '20'), ('steam-l', 'e', 'lantern', 'steam', '10');
            INSERT INTO installations (id, source_id, root_ref, relative_path, available)
                SELECT 'i-' || id, id, 'r', id, 1 FROM sources;
            INSERT INTO assets VALUES ('a-1', 'picture', 'image/png', 3);";
        sqlx::raw_sql(fill).execute(library.database()).await.unwrap();
        fs::write(data.join("assets/picture"), "png").unwrap();
    })
    .await;
    let (status, problem) = tv.play("a", &json!({"workId": "lantern"})).await;
    assert_eq!(
        (status, &problem["code"]),
        (StatusCode::CONFLICT, &json!("SOURCE_CHOICE"))
    );
    let offered: Vec<_> = problem["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["sourceId"].clone())
        .collect();
    assert_eq!(offered, ["gog-l", "steam-l"]);
    let (status, _) = tv
        .play("b", &json!({"workId": "lantern", "sourceId": "steam-l"}))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let detail = tv.get("/works/lantern").await.1;
    assert_eq!(detail["detail"]["sources"].as_array().unwrap().len(), 2);
    // No history is not an error, and an unknown game is.
    assert_eq!(
        tv.get("/works/lantern/history").await,
        (StatusCode::OK, Value::Null)
    );
    assert_eq!(
        tv.get("/works/other/history").await.0,
        StatusCode::NOT_FOUND
    );

    let picture = tv.request(Method::GET, "/assets/a-1").send().await.unwrap();
    assert_eq!(picture.headers()["content-type"], "image/png");
    let tag = picture.headers()["etag"].clone();
    assert_eq!(picture.text().await.unwrap(), "png");
    let again = tv
        .request(Method::GET, "/assets/a-1")
        .header("If-None-Match", tag);
    assert_eq!(answer(again).await.0, StatusCode::NOT_MODIFIED);
}

/// AC-25
#[tokio::test]
async fn an_old_cursor_asks_for_a_fresh_start() {
    let tv = Tv::new("cursor", async |data| {
        let mut library = Library::open(data).await.unwrap();
        let old = "INSERT INTO outbox (topic, payload_json, created_ms) VALUES
            ('launch.changed', '{}', 1), ('launch.changed', '{}', 1)";
        sqlx::raw_sql(old)
            .execute(library.database())
            .await
            .unwrap();
        library.forget_old_events().await.unwrap();
    })
    .await;
    let start = tv.get("/bootstrap").await.1;
    assert_eq!(start["seq"], "2");
    let epoch = start["epoch"].as_str().unwrap();
    for stale in [
        format!("{epoch}&after=1"),
        format!("{epoch}&after=99"),
        "other&after=2".into(),
    ] {
        let news = tv.get(&format!("/events?epoch={stale}")).await.1;
        assert_eq!(news, json!({"kind": "resync_required"}), "{stale}");
    }
    assert!(tv.started.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn strangers_and_a_second_service_are_turned_away() {
    let tv = Tv::new("strangers", async |_| {}).await;
    let endpoint = Endpoint::read(&endpoint_file(&tv.data)).unwrap();
    let hello = |secret: &str, version: u32| {
        let url = format!("{}/session", tv.base);
        tv.http
            .post(url)
            .json(&json!({"secret": secret, "version": version}))
    };
    let good = &endpoint.secret;
    assert_eq!(answer(hello("guess", 1)).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(answer(hello(good, 2)).await.0, StatusCode::CONFLICT);
    let page = hello(good, 1).header("Origin", "https://example.com");
    assert_eq!(answer(page).await.0, StatusCode::FORBIDDEN);
    let rebound = hello(good, 1).header("Host", "example.com");
    assert_eq!(answer(rebound).await.0, StatusCode::FORBIDDEN);
    for path in [
        "/bootstrap",
        "/library",
        "/recent",
        "/assets/a",
        "/events?epoch=a&after=0",
    ] {
        let nobody = tv.http.get(format!("{}{path}", tv.base));
        assert_eq!(answer(nobody).await.0, StatusCode::UNAUTHORIZED, "{path}");
    }
    for path in [
        "/library?limit=0",
        "/library?cursor=x",
        "/library?provider=epic",
        "/library?color=red",
    ] {
        assert_eq!(tv.get(path).await.0, StatusCode::BAD_REQUEST, "{path}");
    }
    let unnamed = tv
        .request(Method::POST, "/launches")
        .json(&json!({"workId": "a"}));
    assert_eq!(answer(unnamed).await.0, StatusCode::BAD_REQUEST);

    assert!(matches!(
        run(&tv.data, Recorder::default(), no_drives()).await,
        Ok(None)
    ));
    assert_eq!(
        answer(tv.request(Method::DELETE, "/session")).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(tv.get("/bootstrap").await.0, StatusCode::UNAUTHORIZED);
}

/// AC-11 and AC-12 with the real library.
#[tokio::test]
async fn themes_come_from_the_inbox_and_a_broken_one_gives_way() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tv = Tv::new("themes", async |data| {
        fs::create_dir_all(data.join("inbox")).unwrap();
        for id in ["stadia", "column"] {
            let theme = fs::read(root.join(format!("themes/{id}.theme.json"))).unwrap();
            let theme: Value = serde_json::from_slice(&theme).unwrap();
            let file = fs::File::create(data.join(format!("inbox/{id}.mctheme"))).unwrap();
            packaging::write(packaging::Kind::Theme, id, 1, &theme, &[], file).unwrap();
        }
        fs::write(data.join("inbox/broken.mctheme"), "not a package").unwrap();
        fs::write(data.join("inbox/notes.txt"), "not listed").unwrap();
    })
    .await;
    let post =
        async |path: &str, body: Value| answer(tv.request(Method::POST, path).json(&body)).await;
    let start = async || {
        post(
            "/theme/start",
            json!({"year": 2026, "month": 12, "day": 28}),
        )
        .await
        .1
    };
    assert_eq!(start().await, Value::Null, "the built-in theme");

    let waiting = tv.get("/packages").await.1;
    let waiting = waiting.as_array().unwrap();
    let files: Vec<_> = waiting
        .iter()
        .map(|package| package["file"].as_str().unwrap())
        .collect();
    assert_eq!(
        files,
        ["broken.mctheme", "column.mctheme", "stadia.mctheme"]
    );
    let activate = async |index: usize| {
        post(
            "/packages/activate",
            json!({"digest": waiting[index]["digest"]}),
        )
        .await
    };
    let (status, problem) = activate(0).await;
    assert_eq!(
        (status, &problem["code"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("BAD_PACKAGE"))
    );
    let unknown = post("/packages/activate", json!({"digest": "../library.db"})).await;
    assert_eq!(unknown.0, StatusCode::NOT_FOUND);
    assert_eq!(
        activate(1).await,
        (StatusCode::OK, json!({"themeId": "column"}))
    );
    assert_eq!(activate(2).await.0, StatusCode::OK);

    // The last one installed is the fixed theme. It never gets to work, so the third try is the
    // built-in one with this ID.
    for _ in 0..2 {
        let shown = start().await;
        assert_eq!(shown["id"], "stadia");
        assert!(shown["directory"].is_string());
    }
    assert_eq!(start().await, json!({"id": "stadia"}));

    let put = async |body: Value| {
        answer(tv.request(Method::PUT, "/appearance").json(&body))
            .await
            .0
    };
    let startup = json!({"mode": "startup", "pool": ["column"], "avoidRepeat": true});
    assert_eq!(put(startup.clone()).await, StatusCode::NO_CONTENT);
    let missing = json!({"mode": "fixed", "themeId": "neon", "pool": [], "avoidRepeat": true});
    assert_eq!(put(missing).await, StatusCode::BAD_REQUEST);
    let shown = start().await;
    assert_eq!(shown["id"], "column");
    assert!(
        Path::new(shown["directory"].as_str().unwrap())
            .join("theme.json")
            .is_file()
    );
    assert_eq!(
        post("/theme/works", json!({"id": "column"})).await.0,
        StatusCode::NO_CONTENT
    );
    let looks = tv.get("/appearance").await.1;
    assert_eq!(looks["appearance"], startup);
    let ids: Vec<_> = looks["themes"].as_array().unwrap().iter().collect();
    let ids: Vec<_> = ids.iter().map(|theme| &theme["id"]).collect();
    assert_eq!(
        ids,
        [
            "stadia",
            "xbox-series-style",
            "switch-style",
            "big-picture-style",
            "column"
        ]
    );
    assert_eq!(looks["themes"][2]["title"], "Nintendo Switch style");

    // A theme that comes with the app starts without a folder, and again after a restart of the app.
    let built_in =
        json!({"mode": "fixed", "themeId": "switch-style", "pool": [], "avoidRepeat": true});
    assert_eq!(put(built_in).await, StatusCode::NO_CONTENT);
    for _ in 0..3 {
        assert_eq!(start().await, json!({"id": "switch-style"}));
    }
}

/// AC-27: what does not work says so, and the shelves are read all the same.
#[tokio::test]
async fn the_service_reports_what_works_here() {
    let tv = Tv::new("capabilities", async |data| {
        let roots = json!([{"name": "gone", "path": data.join("gone"), "contents": "steam"}]);
        fs::write(data.join("roots.json"), roots.to_string()).unwrap();
    })
    .await;
    let (status, report) = tv.get("/capabilities").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["system"], std::env::consts::OS);
    let all = report["capabilities"].as_array().unwrap();
    let status = |id: &str| &all.iter().find(|one| one["id"] == id).unwrap()["status"];
    assert_eq!(status("library.browse"), "available");
    assert_eq!(status("play.steam"), "unavailable");
    assert_eq!(status("find.gog"), "needs_setup");
    assert_eq!(tv.get("/library").await.0, StatusCode::OK);
}

/// AC-33, without a display.
#[tokio::test]
async fn a_display_is_only_looked_for_when_somebody_wants_one() {
    let tv = Tv::new("display", two_stores).await;
    let cards = tv.wait_for(4).await;
    let shown = async || {
        let report = tv.get("/capabilities").await.1;
        let mut all = report["capabilities"].as_array().unwrap().iter();
        all.find(|one| one["id"] == "display.show")
            .map(|one| one["status"].clone())
    };
    let is_on = async || tv.get("/choices").await.1["frontPanel"].clone();
    assert_eq!((is_on().await, shown().await), (json!(false), None));
    let turn = async |on: bool| {
        let request = tv.request(Method::PUT, "/choices");
        answer(request.json(&json!({ "frontPanel": on }))).await.0
    };
    assert_eq!(turn(true).await, StatusCode::NO_CONTENT);
    assert_eq!(is_on().await, json!(true));
    assert_eq!(shown().await, Some(json!("unavailable")));
    // Everything else goes on.
    let (status, _) = tv.play("one", &json!({"workId": cards[1]["id"]})).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let in_use = answer(tv.request(Method::POST, "/in-use")).await.0;
    assert_eq!(in_use, StatusCode::NO_CONTENT);
    assert_eq!(turn(false).await, StatusCode::NO_CONTENT);
    assert_eq!((is_on().await, shown().await), (json!(false), None));
}

/// The first half of AC-7. This test program stands in for the TV app: it notes that it was started
/// and stays open for as long as the file `open` is there.
#[tokio::test]
async fn the_home_command_shows_exactly_one_tv_app() {
    let tv = Tv::new("home", async |_| {}).await;
    let refused = tv.request(Method::POST, "/home");
    let hello = json!({"secret": "wrong", "version": 1});
    assert_eq!(
        answer(refused.json(&hello)).await.0,
        StatusCode::UNAUTHORIZED
    );
    let problem = ask_home(&tv.data).await.unwrap_err();
    assert!(problem.to_string().contains("by hand"), "{problem}");

    let program = std::env::current_exe().unwrap();
    let app = json!({"program": program, "arguments":
        ["--ignored", "--exact", "stands_in_for_the_tv_app", "--skip", tv.data]});
    fs::write(tv.data.join("tv.json"), app.to_string()).unwrap();
    fs::write(tv.data.join("open"), "").unwrap();
    let starts = || {
        fs::read_to_string(tv.data.join("starts"))
            .unwrap_or_default()
            .len()
    };

    // Two presses together.
    let (one, two) = tokio::join!(ask_home(&tv.data), ask_home(&tv.data));
    let mut results = [one.unwrap().unwrap(), two.unwrap().unwrap()];
    results.sort_by_key(|result| *result == HomeResult::Started);
    assert_eq!(results, [HomeResult::Shown, HomeResult::Started]);
    while starts() == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    fs::remove_file(tv.data.join("open")).unwrap();
    while !tv.data.join("closed").exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // Now one that somebody opened by hand reads the news.
    let start = tv.get("/bootstrap").await.1;
    let news = format!("/events?epoch={}&after=", start["epoch"].as_str().unwrap());
    let listens = async {
        let first = tv
            .get(&format!("{news}{}", start["seq"].as_str().unwrap()))
            .await
            .1;
        assert_eq!(first["events"][0]["topic"], "home.asked");
        let next = format!("{news}{}", first["seq"].as_str().unwrap());
        let _ = tokio::time::timeout(Duration::from_secs(1), tv.get(&next)).await;
    };
    let (result, ()) = tokio::join!(ask_home(&tv.data), listens);
    assert_eq!(result.unwrap(), Some(HomeResult::Shown));
    assert_eq!(starts(), 1);
}

#[tokio::test]
async fn a_busy_tv_app_still_hears_that_everything_closes() {
    let mut tv = Tv::new("closing", async |_| {}).await;
    let start = tv.get("/bootstrap").await.1;
    assert!(ask_to_quit(&tv.data).await.unwrap());
    tokio::time::sleep(Duration::from_secs(2)).await;
    let part = |name: &str| start[name].as_str().unwrap().to_owned();
    let news = format!("/events?epoch={}&after={}", part("epoch"), part("seq"));
    let news = tv.get(&news).await.1;
    let mut events = news["events"].as_array().unwrap().iter();
    assert!(events.any(|event| event["topic"] == "app.closing"));
    let closed = tokio::time::timeout(Duration::from_secs(3), &mut tv.service);
    assert_eq!(closed.await.unwrap().unwrap().unwrap(), Some(()));
}

#[test]
#[ignore = "a test above starts it"]
fn stands_in_for_the_tv_app() {
    let data = PathBuf::from(std::env::args_os().next_back().unwrap());
    if !data.is_dir() {
        return;
    }
    let mut starts = fs::OpenOptions::new();
    let mut starts = starts
        .create(true)
        .append(true)
        .open(data.join("starts"))
        .unwrap();
    std::io::Write::write_all(&mut starts, b"x").unwrap();
    while data.join("open").exists() {
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::write(data.join("closed"), "").unwrap();
}

#[tokio::test]
async fn settings_changes_the_folders_and_keeps_keys_to_itself() {
    let tv = Tv::new("settings", two_stores).await;
    tv.wait_for(4).await;
    let folders = tv.get("/folders").await.1;
    let first = &folders["folders"][0];
    assert_eq!(
        (&first["name"], &first["isThere"]),
        (&json!("steam"), &json!(true))
    );
    assert_eq!(folders["folders"][2]["isThere"], false);

    let films = tv.data.join("films");
    write(&films.join("Heat (1995).mkv"), "a film");
    let add = json!({ "path": films });
    let added = answer(tv.request(Method::POST, "/folders").json(&add)).await;
    assert_eq!(
        (added.0, &added.1["contents"]),
        (StatusCode::OK, &json!("movies"))
    );
    // It does not wait for the usual ten minutes.
    let cards = tv.wait_for(5).await;
    assert!(
        cards.iter().any(|card| card["kind"] == "movie"),
        "{cards:?}"
    );
    let again = answer(tv.request(Method::POST, "/folders").json(&add)).await;
    assert_eq!(
        (again.0, &again.1["code"]),
        (StatusCode::CONFLICT, &json!("LISTED"))
    );

    let gone = answer(tv.request(Method::DELETE, "/folders/films")).await;
    assert_eq!(gone.0, StatusCode::NO_CONTENT);
    let movies = tv.get("/library?kind=movie").await.1;
    assert_eq!(movies["cards"][0]["available"], false);
    let gone = answer(tv.request(Method::DELETE, "/folders/films")).await;
    assert_eq!(gone.0, StatusCode::NOT_FOUND);

    let keys = r#"{"tmdb": "very-secret", "elevenlabs": "sound"}"#;
    fs::write(tv.data.join("keys.json"), keys).unwrap();
    let known = tv.get("/keys").await.1;
    assert_eq!(
        known,
        json!([
        {"name": "tmdb", "state": "kept"}, {"name": "anthropic", "state": "missing"},
        {"name": "github", "state": "missing"}, {"name": "igdb", "state": "missing"},
        {"name": "thegamesdb", "state": "missing"}])
    );
    let body = json!({"key": 5});
    let refused = answer(tv.request(Method::PUT, "/keys/anthropic").json(&body)).await;
    assert_eq!(refused.0, StatusCode::BAD_REQUEST);
    let none = answer(
        tv.request(Method::PUT, "/keys/tmdb")
            .json(&json!({"key": ""})),
    )
    .await;
    assert_eq!(none.1["state"], "missing");
    let text = fs::read_to_string(tv.data.join("keys.json")).unwrap();
    assert!(
        text.contains("sound") && !text.contains("very-secret"),
        "{text}"
    );
}

/// Waits until none is waiting or being written.
async fn written(tv: &Tv) -> Value {
    for _ in 0..500 {
        let view = tv.get("/timelines").await.1;
        let all = view["timelines"].as_array().unwrap();
        let is_busy = |one: &Value| one["state"] == "waiting" || one["state"] == "writing";
        if !all.iter().any(is_busy) {
            return view;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the timelines take too long");
}

#[tokio::test]
async fn claude_writes_a_draft_and_the_owner_decides() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let post = axum::routing::post(claude::messages);
    let router = axum::Router::new().route("/v1/messages", post);
    tokio::spawn(async move { axum::serve(listener, router).await });
    let options = Options {
        claude_site: ClaudeSite(address),
        ..no_drives()
    };
    let tv = Tv::with("timelines", options, two_stores).await;
    let cards = tv.wait_for(4).await;
    let work = |index: usize| cards[index]["id"].as_str().unwrap();
    let ask = async |body: Value| answer(tv.request(Method::POST, "/timelines").json(&body)).await;

    let refused = ask(json!({"workId": work(3)})).await;
    assert_eq!(
        (refused.0, &refused.1["code"]),
        (StatusCode::CONFLICT, &json!("NOT_SET_UP"))
    );
    write(&tv.data.join("keys.json"), r#"{"anthropic": "wrong"}"#);
    assert_eq!(ask(json!({"workId": null})).await.0, StatusCode::OK);
    let view = written(&tv).await;
    let all = view["timelines"].as_array().unwrap();
    // The other three would have ended the same way.
    assert_eq!((all.len(), &view["answers"]), (1, &json!(0)), "{view}");
    assert!(
        all[0]["reason"]
            .as_str()
            .unwrap()
            .contains("refuses your key")
    );

    write(&tv.data.join("keys.json"), r#"{"anthropic": "claude-key"}"#);
    let steel = work(3);
    let started = ask(json!({"workId": steel})).await;
    assert_eq!(started.1["without"], 2, "{}", started.1);
    assert_eq!(ask(json!({"workId": steel})).await.1["code"], "BUSY");
    let view = written(&tv).await;
    let draft = view["timelines"].as_array().unwrap().iter();
    let draft = draft.clone().find(|one| one["workId"] == steel).unwrap();
    assert_eq!(
        (&draft["state"], &draft["events"]),
        (&json!("draft"), &json!(3)),
        "{draft}"
    );
    // Two parts of 25,000 tokens in, 5,000 out and one search each.
    assert_eq!((&view["answers"], &view["cents"]), (&json!(1), &json!(42)));

    let path = format!("/timelines/{steel}");
    let read = tv.get(&path).await.1;
    assert_eq!(read["view"]["title"], "Steel Sky • How it came to be");
    assert_eq!(
        (&read["leftOut"], &read["replaces"]),
        (&json!(1), &Value::Null)
    );
    let history = format!("/works/{steel}/history");
    assert_eq!(tv.get(&history).await.1, Value::Null, "it is only a draft");
    let keep = async |body: Value| {
        let request = tv.request(Method::POST, &format!("{path}/keep"));
        answer(request.json(&body)).await
    };
    assert_eq!(keep(json!({})).await.0, StatusCode::NO_CONTENT);
    let kept = tv.get(&history).await.1;
    assert_eq!(
        (&kept["revision"], &kept["view"]["eventCount"]),
        (&json!(1), &json!(3))
    );
    assert_eq!(tv.get(&path).await.0, StatusCode::NOT_FOUND);

    // A second one replaces the first only when the owner agrees.
    fs::write(tv.data.join("keys.json"), r#"{"anthropic": "claude-key"}"#).unwrap();
    ask(json!({"workId": steel})).await;
    written(&tv).await;
    assert_eq!(tv.get(&path).await.1["replaces"], 1);
    assert_eq!(keep(json!({})).await.1["code"], "REVISION_CONFLICT");
    let gone = answer(tv.request(Method::DELETE, &path)).await;
    assert_eq!(gone.0, StatusCode::NO_CONTENT);

    // Stopping leaves nothing behind.
    ask(json!({"workId": null})).await;
    let stopped = answer(tv.request(Method::DELETE, "/timelines")).await;
    assert_eq!(stopped.0, StatusCode::NO_CONTENT);
    let view = written(&tv).await;
    let states: Vec<_> = view["timelines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["state"])
        .collect();
    assert_eq!(
        states,
        [&json!("failed")],
        "only the note from before: {view}"
    );
}

/// Waits until the shared timelines were asked for after a look for games.
async fn checked(tv: &Tv, in_use: usize) -> Value {
    for _ in 0..500 {
        let view = tv.get("/timelines").await.1["collection"].clone();
        if view["state"] == "works" && view["inUse"] == in_use {
            return view;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the shared timelines take too long");
}

/// Steam has Lantern (10) and Orbit (11). GOG has Lantern (20) and Steel Sky (21).
#[tokio::test]
async fn shared_timelines_come_by_themselves_and_stay_up_to_date() {
    let orbit = "timelines/orbit-steam-11.json";
    let steel = "timelines/steel-sky-steam-99.json";
    let mut repository = collection::Repository::default();
    let first = collection::timeline("Orbit", "steam", "11", "First");
    repository.files.insert(orbit.into(), first);
    // From another store, so only the title is the same.
    let same_name = collection::timeline("Steel Sky", "steam", "99", "Another store");
    repository.files.insert(steel.into(), same_name);
    let bad = r#"{"schemaVersion": 1, "game": {"title": "Another Lantern", "gog": ["20"]}}"#;
    let name = "timelines/lantern-gog-20.json";
    repository.files.insert(name.into(), bad.into());
    let (github, site) = collection::plays_github(repository).await;
    let options = Options {
        shared_site: site,
        ..no_drives()
    };
    let tv = Tv::with("shared", options, two_stores).await;
    let cards = tv.wait_for(4).await;
    let work = |title: &str| {
        let card = cards.iter().find(|card| card["title"] == title).unwrap();
        card["id"].as_str().unwrap().to_owned()
    };
    let (orbit_id, steel_id) = (work("Orbit"), work("Steel Sky"));
    let title = async |work: &str| {
        let path = format!("/works/{work}/history");
        tv.get(&path).await.1["view"]["title"].clone()
    };
    let check = async || answer(tv.request(Method::POST, "/collection")).await;
    let view = checked(&tv, 1).await;
    assert_eq!(title(&orbit_id).await, "Orbit • First");
    assert_eq!(view["offered"], json!([steel_id]), "the owner decides");
    // Nobody pays for Steel Sky, or for the Lantern from GOG with its bad file, before looking at what there is.
    assert_eq!(tv.get("/timelines").await.1["without"], 1);

    let path = format!("/collection/timelines/{steel_id}");
    let take = async |body: Value| {
        let request = tv.request(Method::POST, &path);
        answer(request.json(&body)).await
    };
    assert_eq!(take(json!({})).await.0, StatusCode::NO_CONTENT);
    assert_eq!(title(&steel_id).await, "Steel Sky • Another store");
    assert_eq!(take(json!({})).await.1["code"], "REVISION_CONFLICT");

    let change = |file: &str, text: String| {
        let mut github = github.lock().unwrap();
        github.files.insert(file.into(), text);
    };
    assert_eq!(check().await.1, json!({"added": 0, "updated": 0}));
    change(
        orbit,
        collection::timeline("Orbit", "steam", "11", "Second"),
    );
    change(
        steel,
        collection::timeline("Steel Sky", "steam", "99", "New"),
    );
    assert_eq!(check().await.1, json!({"added": 0, "updated": 2}));
    assert_eq!(title(&orbit_id).await, "Orbit • Second");
    assert_eq!(title(&steel_id).await, "Steel Sky • New");

    // Without its note, the history counts as the owner's own. No check replaces it.
    fs::write(tv.data.join("timelines/SHARED.json"), "{}").unwrap();
    change(orbit, collection::timeline("Orbit", "steam", "11", "Third"));
    assert_eq!(check().await.1, json!({"added": 0, "updated": 0}));
    assert_eq!(title(&orbit_id).await, "Orbit • Second");
    let view = tv.get("/timelines").await.1["collection"].clone();
    assert!(
        view["offered"]
            .as_array()
            .unwrap()
            .contains(&json!(orbit_id))
    );
    let again = tv.request(Method::POST, &format!("/collection/timelines/{orbit_id}"));
    let again = answer(again.json(&json!({"expectedRevision": 2}))).await;
    assert_eq!(again.0, StatusCode::NO_CONTENT);
    assert_eq!(title(&orbit_id).await, "Orbit • Third");
}

/// Gives Steel Sky a history of the owner's own, and shares it.
async fn share_steel_sky(
    name: &str,
    repository: collection::Repository,
) -> (collection::Shared, Value) {
    let (github, site) = collection::plays_github(repository).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let post = axum::routing::post(claude::messages);
    let router = axum::Router::new().route("/v1/messages", post);
    tokio::spawn(async move { axum::serve(listener, router).await });
    let options = Options {
        shared_site: site,
        claude_site: ClaudeSite(address),
        ..no_drives()
    };
    let tv = Tv::with(name, options, two_stores).await;
    let cards = tv.wait_for(4).await;
    let steel = cards[3]["id"].as_str().unwrap();
    let share = async || {
        let request = tv.request(Method::POST, "/collection/timelines");
        answer(request.json(&json!({"workId": steel}))).await
    };
    assert_eq!(share().await.1["code"], "NOT_SET_UP");
    let keys = r#"{"anthropic": "claude-key", "github": "wrong"}"#;
    write(&tv.data.join("keys.json"), keys);
    let ask = tv.request(Method::POST, "/timelines");
    answer(ask.json(&json!({"workId": steel}))).await;
    written(&tv).await;
    let keep = tv.request(Method::POST, &format!("/timelines/{steel}/keep"));
    assert_eq!(
        answer(keep.json(&json!({}))).await.0,
        StatusCode::NO_CONTENT
    );
    let view = tv.get("/timelines").await.1["collection"].clone();
    assert_eq!(view["own"], json!([steel]));

    let refused = share().await;
    assert_eq!(refused.0, StatusCode::BAD_GATEWAY);
    let message = refused.1["message"].as_str().unwrap();
    assert!(message.contains("doesn't know your key"), "{message}");
    assert!(github.lock().unwrap().writes.is_empty());
    let keys = r#"{"anthropic": "claude-key", "github": "github-key"}"#;
    fs::write(tv.data.join("keys.json"), keys).unwrap();
    let shared = share().await;
    if github.lock().unwrap().is_read_only {
        return (github, shared.1);
    }
    assert_eq!(shared.0, StatusCode::OK, "{}", shared.1);
    let view = tv.get("/timelines").await.1["collection"].clone();
    assert_eq!((&view["own"], &view["inUse"]), (&json!([]), &json!(1)));
    assert_eq!(share().await.0, StatusCode::BAD_GATEWAY, "once is enough");
    (github, shared.1)
}

fn ours() -> collection::Repository {
    collection::Repository {
        is_ours: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn the_owner_shares_whatever_github_says_about_the_key() {
    let repository = collection::Repository {
        is_owner: true,
        ..Default::default()
    };
    let (github, shared) = share_steel_sky("share-owner", repository).await;
    assert_eq!(shared["waits"], false);
    assert_eq!(github.lock().unwrap().writes.len(), 3, "without a copy");
}

#[tokio::test]
async fn a_key_that_may_not_share_says_what_it_needs() {
    for (name, is_owner, needs) in [
        ("read-only-owner", true, "Contents to read and write"),
        ("read-only-other", false, "public_repo"),
    ] {
        let repository = collection::Repository {
            is_owner,
            is_read_only: true,
            ..Default::default()
        };
        let (_, refused) = share_steel_sky(name, repository).await;
        let message = refused["message"].as_str().unwrap();
        assert!(message.contains(needs), "{message}");
    }
}

#[tokio::test]
async fn the_owner_of_the_collection_adds_a_timeline_at_once() {
    let (github, shared) = share_steel_sky("share-ours", ours()).await;
    assert_eq!(
        shared,
        json!({"count": 1, "address": "https://github.com/a/change", "waits": false})
    );
    let github = github.lock().unwrap();
    let paths: Vec<_> = github
        .writes
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    let repository = "repos/people/timelines/git";
    assert_eq!(
        paths,
        ["trees", "commits", "refs/heads/main"].map(|path| format!("{repository}/{path}"))
    );
    let file = &github.writes[0].1["tree"][0];
    assert_eq!(file["path"], "timelines/steel-sky-gog-21.json");
    let text: Value = serde_json::from_str(file["content"].as_str().unwrap()).unwrap();
    assert_eq!(text["game"], json!({"title": "Steel Sky", "gog": ["21"]}));
    assert_eq!(text["title"], "Steel Sky • How it came to be");
    let person = &github.writes[1].1["author"];
    assert_eq!(person["email"], "7+somebody@users.noreply.github.com");
}

#[tokio::test]
async fn everybody_else_makes_a_pull_request() {
    let (github, shared) = share_steel_sky("share-theirs", collection::Repository::default()).await;
    assert_eq!(
        (&shared["address"], &shared["waits"]),
        (&json!("https://github.com/a/request"), &json!(true))
    );
    let github = github.lock().unwrap();
    let paths: Vec<_> = github
        .writes
        .iter()
        .map(|(path, _)| path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            "repos/people/timelines/forks",
            "repos/somebody/timelines/merge-upstream",
            "repos/somebody/timelines/git/trees",
            "repos/somebody/timelines/git/commits",
            "repos/somebody/timelines/git/refs",
            "repos/people/timelines/pulls",
        ]
    );
    let head = github.writes[5].1["head"].as_str().unwrap();
    assert!(head.starts_with("somebody:timelines-"), "{head}");
}
