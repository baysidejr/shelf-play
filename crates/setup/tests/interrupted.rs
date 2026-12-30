//! NFR-9: every kind of write is stopped 20 times by ending the program in the middle of it. A second
//! copy of this test program does the writing, again and again, until it is killed.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use broker::{Broker, Launcher, Started};
use contracts::{LaunchRequest, LaunchState, TagTarget};
use desktop::{Disc, DiscDrive, Volume};
use domain::{Found, Id, Mode, Provider, Rotation, WorkKind};
use installer::Installer;
use library::{Filter, Installed, Library, Origin};
use loopback::Endpoint;
use media_core::{Drives, Options, SharedSite, endpoint_file, run};
use packaging::{Asset, Kind};
use reqwest::{Client, Method};
use serde_json::{Value, json};
use setup::{Setup, Shortcuts, Start, Version};
use studio_core::{Caller, Grant, Workspace};
use tokio::sync::Mutex;

const TIMES: u64 = 20;
const LONGEST: Duration = Duration::from_secs(30);
const SLOWEST: Duration = Duration::from_secs(5);
/// What the stand-in for MakeMKV writes, in parts.
const FILM: usize = 40 * 64 * 1024;

/// Starts the writer, and stops it `step` microseconds later each time. `check` looks at what it left behind, and
/// says how far it got. A computer that is too slow to finish anything in between gets more time after that.
async fn interrupt(what: &str, step: u64, check: impl AsyncFn(&Path) -> usize) {
    let room = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let room = room.join(format!("interrupted-{what}-{}", std::process::id()));
    fs::create_dir_all(&room).unwrap();
    let mut done = 0;
    let mut time = 0;
    let mut wait = Duration::ZERO;
    while time < TIMES || (done == 0 && wait < SLOWEST) {
        wait = if time < TIMES {
            Duration::from_micros(1_700 + time * step)
        } else {
            wait * 2
        };
        time += 1;
        let ready = room.join("ready");
        let _ = fs::remove_file(&ready);
        let mut writer = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "writes", "--ignored", "--nocapture"])
            .env("WRITES", what)
            .env("ROOM", &room)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !ready.exists() {
            assert!(writer.try_wait().unwrap().is_none(), "{what} stopped early");
            assert!(start.elapsed() < LONGEST, "{what} does not begin");
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        tokio::time::sleep(wait).await;
        assert!(writer.try_wait().unwrap().is_none(), "{what} stopped early");
        writer.kill().unwrap();
        writer.wait().unwrap();
        done = check(&room).await;
    }
    assert!(done > 0, "{what} never got anything done");
    let _ = fs::remove_dir_all(room);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "the tests below start it"]
async fn writes() {
    let room = PathBuf::from(std::env::var_os("ROOM").unwrap());
    let what = std::env::var("WRITES").unwrap();
    // Nobody may be there any more to stop it.
    std::thread::spawn(|| {
        std::thread::sleep(LONGEST);
        std::process::exit(1);
    });
    match what.as_str() {
        "library" => write_library(&room).await,
        "launch" => write_launches(&room).await,
        "theme" => write_themes(&room),
        "service" => write_through_the_service(&room).await,
        "workspace" => write_projects(&room).await,
        "upgrade" => write_versions(&room).await,
        _ => panic!("{what}"),
    }
}

fn begin(room: &Path) {
    File::create(room.join("ready")).unwrap();
}

fn id(text: &str) -> Id {
    text.try_into().unwrap()
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sample(file: &str) -> Value {
    serde_json::from_slice(&fs::read(root().join(file)).unwrap()).unwrap()
}

fn game(number: usize) -> Found {
    Found {
        kind: WorkKind::Game,
        provider: Provider::Gog,
        external_id: number.to_string(),
        title: format!("Game {number}"),
        relative_path: format!("Game {number}"),
    }
}

async fn count(library: &mut Library, query: &'static str) -> usize {
    let found: i64 = sqlx::query_scalar(query)
        .fetch_one(library.database())
        .await
        .unwrap();
    found.try_into().unwrap()
}

/// Opens it as the service does, and looks for anything that points nowhere.
async fn sound_library(data: &Path) -> Library {
    let mut library = Library::open(data).await.unwrap();
    let state: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(library.database())
        .await
        .unwrap();
    assert_eq!(state, "ok");
    let broken = "SELECT count(*) FROM pragma_foreign_key_check";
    assert_eq!(count(&mut library, broken).await, 0);
    library
}

/// Two copies of a game for merging, and the game with the story.
async fn write_library(room: &Path) {
    let mut library = Library::open(room).await.unwrap();
    let profile = library.first_profile().await.unwrap();
    let story = "INSERT OR IGNORE INTO works (id, kind, title, sort_title)
            VALUES ('steel-sky', 'game', 'Beneath a Steel Sky', 'beneath a steel sky');
        INSERT OR IGNORE INTO editions VALUES ('steel', 'steel-sky', '');";
    sqlx::raw_sql(story)
        .execute(library.database())
        .await
        .unwrap();
    let mut story = sample("stories/steel-story.json");
    let picture = |name: &str| Asset {
        name: "scan.webp".into(),
        path: root().join("fixtures/art").join(name),
    };
    let first = count(&mut library, "SELECT count(*) FROM sources").await;
    begin(room);
    for round in first..usize::MAX {
        let new: Vec<Found> = (round * 10..round * 10 + 10).map(game).collect();
        let mut scan = library.begin_scan("games").await.unwrap();
        library.record(&mut scan, &new).await.unwrap();
        // The games of the round before are gone now.
        library.finish_scan(scan).await.unwrap();

        story["title"] = format!("Story {round}").into();
        let package = room.join("story.mchistory");
        let art = ["orbit-art.webp", "lantern-art.webp"][round % 2];
        let file = File::create(&package).unwrap();
        packaging::write(
            Kind::History,
            "steel-story",
            1,
            &story,
            &[picture(art)],
            file,
        )
        .unwrap();
        let active = library.active_revision(&id("steel-story")).await.unwrap();
        library.publish(&package, active).await.unwrap();

        let filter = Filter {
            available: true,
            ..Filter::default()
        };
        let page = library.browse(&filter, None, 10).await.unwrap();
        let (keep, other) = (&page.cards[0].id, &page.cards[1].id);
        let merge = library.merge(keep, other).await.unwrap();
        library.undo_merge(merge).await.unwrap();
        library.hide(keep, true).await.unwrap();
        let target = TagTarget {
            work_id: other.clone(),
            source_id: None,
        };
        let tag = format!("{round:064}");
        library.pair_tag(&profile, &tag, &target).await.unwrap();
        let rotation = Rotation::new(Mode::Fixed(id("stadia")), Default::default());
        library.set_rotation(&profile, &rotation).await.unwrap();
    }
}

#[tokio::test]
async fn the_library_never_holds_half_of_anything() {
    interrupt("library", 4_310, async |room| {
        let mut library = sound_library(room).await;
        let games = count(&mut library, "SELECT count(*) FROM sources").await;
        assert_eq!(games % 10, 0, "a part of a scan is in as a whole or not");
        // Between merging and separating, a title can hold two copies. Nothing is ever lost.
        let lost = "SELECT count(*) FROM sources s WHERE NOT EXISTS
            (SELECT 1 FROM editions e WHERE e.id = s.edition_id AND e.work_id = s.work_id)
            OR NOT EXISTS (SELECT 1 FROM installations i WHERE i.source_id = s.id)";
        assert_eq!(count(&mut library, lost).await, 0);
        let profile = library.first_profile().await.unwrap();
        let found = library
            .history_of(&id("steel-sky"), &profile)
            .await
            .unwrap();
        if let Some(reading) = found {
            let text = serde_json::to_value(&reading.view).unwrap();
            assert_eq!(text["eventCount"], 9, "{text}");
        }
        for asset in sqlx::query_scalar::<_, String>("SELECT id FROM assets")
            .fetch_all(library.database())
            .await
            .unwrap()
        {
            library.picture(&id(&asset)).await.unwrap();
        }
        games
    })
    .await;
}

/// Writes down each start, as a player that opens a window would show it.
struct Player(PathBuf);

impl Launcher for Player {
    async fn start(&self, _: &Installed) -> Started {
        note(&self.0.join("started"), "x");
        Started::HandedOff
    }
}

fn note(file: &Path, text: &str) {
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(file)
        .unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

async fn player(room: &Path) -> (Broker<Player>, Arc<Mutex<Library>>, Id, LaunchRequest) {
    let mut library = Library::open(room).await.unwrap();
    let profile = library.first_profile().await.unwrap();
    let mut scan = library.begin_scan("games").await.unwrap();
    library.record(&mut scan, &[game(1)]).await.unwrap();
    let page = library.browse(&Filter::default(), None, 1).await.unwrap();
    let request = LaunchRequest {
        work_id: page.cards[0].id.clone(),
        edition_id: None,
        source_id: None,
        return_to: None,
        instead_of: None,
    };
    let library = Arc::new(Mutex::new(library));
    let broker = Broker::new(library.clone(), Player(room.into())).await;
    (broker.unwrap(), library, profile, request)
}

async fn write_launches(room: &Path) {
    let (broker, library, profile, mut request) = player(room).await;
    // Whatever ran when the last writer was stopped.
    let running = "SELECT id FROM launch_intents WHERE state = 'unknown'
        ORDER BY rowid DESC LIMIT 1";
    let running: Option<String> = sqlx::query_scalar(running)
        .fetch_optional(library.lock().await.database())
        .await
        .unwrap();
    request.instead_of = running.as_deref().map(id);
    begin(room);
    loop {
        let key = loopback::random_token().unwrap();
        let _ = fs::remove_file(room.join("started"));
        fs::write(room.join("key"), &key).unwrap();
        let receipt = broker
            .launch(&profile, &key, Origin::Remote, &request)
            .await
            .unwrap()
            .unwrap();
        let mut library = library.lock().await;
        library
            .advance(&receipt.id, LaunchState::Ended, None)
            .await
            .unwrap();
        request.instead_of = None;
        note(&room.join("ended"), "x");
    }
}

#[tokio::test]
async fn a_repeated_press_never_starts_a_game_twice() {
    interrupt("launch", 4_310, async |room| {
        drop(sound_library(room).await);
        let starts = || fs::read(room.join("started")).map_or(0, |text| text.len());
        // The TV app never got its answer, so it asks again with the same key.
        if let Ok(key) = fs::read_to_string(room.join("key"))
            && !key.is_empty()
        {
            let (broker, _, profile, request) = player(room).await;
            for _ in 0..2 {
                let answer = broker
                    .launch(&profile, &key, Origin::Remote, &request)
                    .await;
                let _ = answer.unwrap();
                assert!(starts() <= 1, "it started {} times", starts());
            }
        }
        fs::read(room.join("ended")).map_or(0, |text| text.len())
    })
    .await;
}

fn write_themes(room: &Path) {
    let mut theme = sample("themes/stadia.theme.json");
    let mut installer = Installer::open(&room.join("appearance")).unwrap();
    begin(room);
    for round in 1..u32::MAX {
        theme["title"] = format!("Stadia {} {round}", std::process::id()).into();
        let package = room.join("stadia.mctheme");
        let file = File::create(&package).unwrap();
        packaging::write(Kind::Theme, "stadia", round, &theme, &[], file).unwrap();
        installer.install(&package, |_| Ok(())).unwrap();
        assert!(installer.start(&id("stadia")).unwrap().is_some());
        installer.works(&id("stadia")).unwrap();
    }
}

#[tokio::test]
async fn an_installed_theme_always_opens() {
    interrupt("theme", 4_310, async |room| {
        let mut installer = Installer::open(&room.join("appearance")).unwrap();
        if !installer.usable().contains(&id("stadia")) {
            return 0;
        }
        let folder = installer.start(&id("stadia")).unwrap().unwrap();
        let theme: Value =
            serde_json::from_slice(&fs::read(folder.join("theme.json")).unwrap()).unwrap();
        assert_eq!(theme["id"], "stadia");
        installer.works(&id("stadia")).unwrap();
        1
    })
    .await;
}

/// The service with a disc in its drive, and a drive with a game on it.
struct Tv {
    http: Client,
    base: String,
    token: String,
}

impl Tv {
    async fn start(room: &Path) -> Self {
        let data = room.join("data");
        let _ = fs::remove_file(endpoint_file(&data));
        for folder in ["data", "films", "drive/Games/Orbit", "disc/VIDEO_TS"] {
            fs::create_dir_all(room.join(folder)).unwrap();
        }
        fs::write(room.join("drive/Games/Orbit/orbit.exe"), "a program").unwrap();
        fs::write(room.join("disc/VIDEO_TS/VIDEO_TS.IFO"), "a disc").unwrap();
        let films = json!([{"name": "films", "path": room.join("films"), "contents": "movies"}]);
        fs::write(data.join("roots.json"), films.to_string()).unwrap();
        let tool = json!({"program": std::env::current_exe().unwrap(), "arguments":
            ["--exact", "plays_makemkv", "--ignored", "--nocapture", "--"]});
        fs::write(data.join("backup.json"), tool.to_string()).unwrap();
        let drive = Volume {
            id: "volume-1".into(),
            path: room.join("drive"),
            name: "Red".into(),
        };
        let disc = DiscDrive {
            device: "E:".into(),
            disc: Some(Disc {
                path: room.join("disc"),
                label: "HARBOR_LIGHTS".into(),
            }),
        };
        let options = Options {
            drives: Drives::new(move || vec![drive.clone()])
                .with_discs(move |_| vec![disc.clone()]),
            // No test asks the real one.
            shared_site: SharedSite {
                files: "http://127.0.0.1:9".into(),
                api: "http://127.0.0.1:9".into(),
                repository: "nobody/nothing".into(),
            },
            ..Options::default()
        };
        let folder = data.clone();
        tokio::spawn(async move {
            // The one that the test had before may need a moment to let go of the folder.
            while run(&folder, Nothing, options.clone())
                .await
                .unwrap()
                .is_none()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        let endpoint = loop {
            match Endpoint::read(&endpoint_file(&data)) {
                Ok(endpoint) => break endpoint,
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        };
        let mut tv = Self {
            http: Client::builder().no_proxy().build().unwrap(),
            base: format!("http://{}/v1", endpoint.address),
            token: String::new(),
        };
        let hello = json!({"secret": endpoint.secret, "version": 1});
        let session = tv.ask(Method::POST, "/session", &hello).await;
        tv.token = session["token"].as_str().unwrap().into();
        tv
    }

    async fn ask(&self, method: Method, path: &str, body: &Value) -> Value {
        let request = self
            .http
            .request(method.clone(), format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .header("Idempotency-Key", loopback::random_token().unwrap())
            .json(body);
        let reply = request.send().await.unwrap();
        // Windows can't delete what another program still writes.
        let may_wait = method == Method::DELETE;
        assert!(may_wait || !reply.status().is_server_error(), "{path}");
        let text = reply.bytes().await.unwrap();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    async fn read(&self, path: &str) -> Value {
        self.ask(Method::GET, path, &Value::Null).await
    }

    /// Waits for them to end, and deletes what they left.
    async fn clear_jobs(&self) {
        let start = Instant::now();
        while let Some(job) = self.read("/jobs").await[0]["id"].as_str() {
            assert!(start.elapsed() < LONGEST, "{job} does not end");
            let path = format!("/jobs/{job}");
            self.ask(Method::DELETE, &path, &Value::Null).await;
        }
    }

    /// Waits until the first look at the drives is over.
    async fn devices(&self) -> Value {
        loop {
            let devices = self.read("/devices").await;
            let film = &devices["discDrives"][0]["film"];
            if !film.is_null() && !devices["drives"][0].is_null() {
                return devices;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

struct Nothing;

impl Launcher for Nothing {
    async fn start(&self, _: &Installed) -> Started {
        Started::Unknown
    }
}

#[test]
#[ignore = "the service starts it"]
fn plays_makemkv() {
    let arguments: Vec<String> = std::env::args().skip_while(|text| text != "--").collect();
    let has = |text: &str| arguments.iter().any(|argument| argument == text);
    if has("info") {
        println!("DRV:0,2,999,12,\"BD-RE\",\"HARBOR_LIGHTS\",\"E:\"");
        println!("TINFO:0,9,0,\"1:52:13\"");
    } else if has("mkv") {
        let film = Path::new(arguments.last().unwrap()).join("title_t00.mkv");
        let mut film = File::create(film).unwrap();
        for _ in 0..40 {
            // Each part begins as a video file does.
            let mut part = [7; FILM / 40];
            part[..4].copy_from_slice(&[0x1A, 0x45, 0xDF, 0xA3]);
            film.write_all(&part).unwrap();
        }
    }
}

async fn write_through_the_service(room: &Path) {
    let tv = Tv::start(room).await;
    let devices = tv.devices().await;
    let disc = json!({"discId": devices["discDrives"][0]["id"], "mode": "film",
        "destination": "films"});
    let drive = devices["drives"][0]["id"].as_str().unwrap();
    begin(room);
    loop {
        let job = tv.ask(Method::POST, "/backups", &disc).await;
        assert!(job["id"].is_string(), "{job}");
        let games = tv.read(&format!("/devices/{drive}/games")).await;
        let cartridge = json!({"driveId": drive, "gameId": games[0]["id"]});
        tv.ask(Method::POST, "/registrations", &cartridge).await;
        let now = tv.read("/devices").await;
        let cartridge = &now["drives"][0]["cartridge"]["id"];
        let path = format!("/registrations/{}", cartridge.as_str().unwrap());
        tv.ask(Method::DELETE, &path, &Value::Null).await;
        tv.clear_jobs().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_film_is_whole_and_a_drive_can_be_approved_again() {
    interrupt("service", 53_000, async |room| {
        // Settles what was left open, as after a power cut.
        let (runtime, room) = (tokio::runtime::Runtime::new().unwrap(), room.to_owned());
        let looks = async move {
            let tv = Tv::start(&room).await;
            let devices = tv.devices().await;
            let state = &devices["drives"][0]["state"];
            assert!(
                ["ready", "empty", "needs-review"].contains(&state.as_str().unwrap()),
                "{devices}"
            );
            let jobs = tv.read("/jobs").await;
            for job in jobs.as_array().unwrap() {
                assert!(
                    ["completed", "interrupted", "failed"]
                        .contains(&job["state"].as_str().unwrap()),
                    "{jobs}"
                );
            }
            tv.clear_jobs().await;
            let mut films = Vec::new();
            for folder in fs::read_dir(room.join("films")).unwrap() {
                let folder = folder.unwrap();
                if folder.file_name().to_string_lossy().starts_with('.') {
                    let left = fs::read_dir(folder.path()).unwrap().count();
                    assert_eq!(left, 0, "nothing is left of a stopped copy");
                    continue;
                }
                let files: Vec<_> = fs::read_dir(folder.path()).unwrap().collect();
                assert_eq!(files.len(), 1, "{folder:?}");
                let file = files[0].as_ref().unwrap();
                assert_eq!(file.metadata().unwrap().len(), FILM as u64, "{file:?}");
                films.push(folder.path());
            }
            let start = Instant::now();
            loop {
                let page = tv
                    .read("/library?provider=file&available=true&limit=5000")
                    .await;
                if page["cards"].as_array().unwrap().len() == films.len() {
                    break films.len();
                }
                assert!(
                    start.elapsed() < LONGEST,
                    "{} films, but {page}",
                    films.len()
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let films = runtime.spawn(looks).await.unwrap();
        // Stops the service in it.
        runtime.shutdown_background();
        films
    })
    .await;
}

async fn write_projects(room: &Path) {
    let workspace = Workspace::open(room).await.unwrap();
    let create = json!({"projectId": "stadia", "kind": "theme", "operationId": "create"});
    workspace
        .call(&author(), "studio_create", create)
        .await
        .unwrap();
    let read = json!({"projectId": "stadia"});
    let head = workspace
        .call(&author(), "studio_read", read)
        .await
        .unwrap();
    let mut theme = sample("themes/stadia.theme.json");
    begin(room);
    for base in head["revision"].as_u64().unwrap()..u64::MAX {
        theme["title"] = format!("Stadia {}", base + 1).into();
        let write = json!({"projectId": "stadia", "baseRevision": base,
            "operationId": format!("write-{base}"),
            "changes": [{"op": "set_document", "document": theme}]});
        workspace
            .call(&author(), "studio_apply", write)
            .await
            .unwrap();
    }
}

fn author() -> Caller {
    Caller {
        name: "studio".into(),
        grants: vec![Grant::Read, Grant::Edit],
    }
}

#[tokio::test]
async fn a_project_opens_with_its_last_whole_revision() {
    interrupt("workspace", 4_310, async |room| {
        let workspace = Workspace::open(room).await.unwrap();
        let read = json!({"projectId": "stadia"});
        let head = workspace
            .call(&author(), "studio_read", read)
            .await
            .unwrap();
        let revision = head["revision"].as_u64().unwrap();
        if revision > 0 {
            assert_eq!(head["document"]["title"], format!("Stadia {revision}"));
        }
        usize::try_from(revision).unwrap()
    })
    .await;
}

/// Keeps in a file where everything points to.
struct Pointer(PathBuf);

impl Shortcuts for Pointer {
    fn point_to(&self, app: &Path, _: Option<Start>) -> std::io::Result<()> {
        let draft = self.0.with_extension("draft");
        fs::write(&draft, app.to_str().unwrap())?;
        fs::rename(draft, &self.0)
    }

    fn clear(&self) -> std::io::Result<()> {
        Ok(())
    }
}

fn setup_in(room: &Path) -> Setup<Pointer> {
    Setup {
        programs: room.join("programs"),
        data: room.join("data"),
        shortcuts: Pointer(room.join("pointer")),
    }
}

fn build(room: &Path, name: &str) -> (PathBuf, Version) {
    let folder = room.join("builds").join(name);
    fs::create_dir_all(folder.join("themes")).unwrap();
    fs::write(folder.join("themes/stadia.theme.json"), name).unwrap();
    for part in ["media-center", "media-core", "media-center-setup"] {
        let file = format!("{part}{}", std::env::consts::EXE_SUFFIX);
        fs::write(folder.join(file), name).unwrap();
    }
    let version = Version {
        name: name.into(),
        library: library::VERSION,
    };
    (folder, version)
}

async fn write_versions(room: &Path) {
    let setup = setup_in(room);
    fs::create_dir_all(&setup.data).unwrap();
    let mut library = Library::open(&setup.data).await.unwrap();
    let mut scan = library.begin_scan("games").await.unwrap();
    library.record(&mut scan, &[game(1)]).await.unwrap();
    drop(library);
    let builds = ["one", "two", "three"].map(|name| build(room, name));
    begin(room);
    for (folder, version) in builds.iter().cycle() {
        setup.install(folder, version).await.unwrap();
        if version.name == "two" {
            setup.go_back().await.unwrap();
        }
        note(&room.join("done"), "x");
    }
}

#[tokio::test]
async fn an_upgrade_leaves_one_version_that_works() {
    interrupt("upgrade", 4_310, async |room| {
        let setup = setup_in(room);
        if let Ok(app) = fs::read_to_string(room.join("pointer")) {
            let folder = Path::new(&app).parent().unwrap();
            let name = fs::read_to_string(folder.join("themes/stadia.theme.json")).unwrap();
            assert_eq!(folder.file_name().unwrap(), name.as_str());
            assert_eq!(
                fs::read_to_string(&app).unwrap(),
                name,
                "all of it is there"
            );
        }
        let mut library = sound_library(&setup.data).await;
        assert_eq!(count(&mut library, "SELECT count(*) FROM works").await, 1);
        drop(library);
        // Doing it again always works.
        let (folder, version) = build(room, "three");
        setup.install(&folder, &version).await.unwrap();
        let app = fs::read_to_string(room.join("pointer")).unwrap();
        assert_eq!(fs::read_to_string(app).unwrap(), "three");
        fs::read(room.join("done")).map_or(0, |text| text.len())
    })
    .await;
}
