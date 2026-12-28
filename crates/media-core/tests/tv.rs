//! The real TV app on a real service, with sample games and a launcher that only takes notes.
//! Needs the pinned Godot, so `tools/check.sh` runs it.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use broker::{Launcher, Started};
use desktop::{Disc, DiscDrive, Volume};
use futures_util::SinkExt;
use library::{Installed, Library};
use media_core::{Drives, Options, endpoint_file, run};
use packaging::Kind;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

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

/// Stands in for Zaparoo: says what the numbered files in a folder hold, as soon as they appear.
async fn plays_zaparoo(listener: TcpListener, taps: PathBuf) {
    let (stream, _) = listener.accept().await.unwrap();
    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
    let mut number = 1;
    loop {
        let file = taps.join(format!("{number}.tap"));
        while !file.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let method = fs::read_to_string(file).unwrap();
        let token = json!({"type": "ntag", "uid": "04a1b2c3", "text": "", "readerId": "r1",
            "scanTime": "2026-12-28T04:00:00Z"});
        let news = json!({"jsonrpc": "2.0", "method": method, "params": token});
        socket.send(Message::text(news.to_string())).await.unwrap();
        number += 1;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Godot"]
async fn somebody_uses_the_tv_app() {
    let name = format!("tv-{}", std::process::id());
    let data = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&data).unwrap();
    fill(&data).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    fs::write(data.join("tags.json"), json!({ "port": port }).to_string()).unwrap();
    let zaparoo = tokio::spawn(plays_zaparoo(listener, data.join("taps")));
    let started = Recorder::default();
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
            let drives = drives.with_discs(move |_| {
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
    if let Ok(pictures) = pictures {
        command.arg(format!("--pictures={pictures}"));
    }
    let output = tokio::task::spawn_blocking(move || command.output().unwrap());
    let output = output.await.unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
    assert!(!text.contains("SCRIPT ERROR"), "{text}");

    let started = started.0.lock().unwrap().clone();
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
    service.abort();
    zaparoo.abort();
    let _ = fs::remove_dir_all(&data);
}
