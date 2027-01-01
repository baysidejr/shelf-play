//! Installing, upgrading and going back, with this build standing in for every version.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use broker::{Launcher, Started};
use library::{Installed, Library};
use media_core::{Drives, Options, SharedSite, endpoint_file, is_running, run};
use setup::{Setup, SetupError, Shortcuts, Start, Version};

/// The TV app, and the service if it starts with the computer. Then the service may open the TV app.
type Target = (PathBuf, Option<(PathBuf, bool)>);

/// Remembers where everything points to.
#[derive(Clone, Default)]
struct Notes(Arc<Mutex<Option<Target>>>);

impl Shortcuts for Notes {
    fn point_to(&self, app: &Path, start: Option<Start>) -> std::io::Result<()> {
        let start = start.map(|start| (start.service.into(), start.opens_tv));
        *self.0.lock().unwrap() = Some((app.into(), start));
        Ok(())
    }

    fn clear(&self) -> std::io::Result<()> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

struct Nothing;

impl Launcher for Nothing {
    async fn start(&self, _: &Installed) -> Started {
        Started::Unknown
    }
}

struct Room {
    folder: PathBuf,
    setup: Setup<Notes>,
}

impl Room {
    fn new(name: &str) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let folder = folder.join(format!("setup-{name}-{}", std::process::id()));
        let setup = Setup {
            programs: folder.join("programs"),
            data: folder.join("data"),
            shortcuts: Notes::default(),
        };
        Self { folder, setup }
    }

    /// The unpacked zip file of a version.
    fn build(&self, name: &str, library: usize) -> (PathBuf, Version) {
        let folder = self.folder.join(name);
        fs::create_dir_all(folder.join("themes")).unwrap();
        fs::write(folder.join("themes/stadia.theme.json"), name).unwrap();
        let program = |name: &str| format!("{name}{}", std::env::consts::EXE_SUFFIX);
        for part in ["media-center", "media-core", "media-center-setup"] {
            fs::write(folder.join(program(part)), name).unwrap();
        }
        let version = Version {
            name: name.into(),
            library,
        };
        (folder, version)
    }

    async fn note(&self, name: &str) {
        let mut library = Library::open(&self.setup.data).await.unwrap();
        let add = "INSERT INTO profiles VALUES (?1, ?1)";
        let added = sqlx::query(add).bind(name).execute(library.database());
        added.await.unwrap();
    }

    async fn notes(&self) -> Vec<String> {
        let mut library = Library::open(&self.setup.data).await.unwrap();
        sqlx::query_scalar("SELECT name FROM profiles ORDER BY name")
            .fetch_all(library.database())
            .await
            .unwrap()
    }

    /// Whether the TV app opens with the computer.
    fn opens_tv(&self) -> bool {
        let shown = self.setup.shortcuts.0.lock().unwrap().clone();
        shown.unwrap().1.is_some_and(|(_, opens_tv)| opens_tv)
    }

    /// The version that the shortcuts point to, and whether it starts with the computer.
    fn shown(&self) -> (String, bool) {
        let (app, service) = self.setup.shortcuts.0.lock().unwrap().clone().unwrap();
        let folder = app.parent().unwrap();
        assert!(
            service
                .iter()
                .all(|(service, _)| service.starts_with(folder))
        );
        let name = fs::read_to_string(folder.join("themes/stadia.theme.json")).unwrap();
        assert_eq!(folder.file_name().unwrap(), name.as_str());
        (name, service.is_some())
    }

    fn versions(&self) -> Vec<String> {
        let folders = fs::read_dir(self.setup.programs.join("versions")).unwrap();
        let name = |folder: fs::DirEntry| folder.file_name().into_string().unwrap();
        let mut names: Vec<_> = folders.map(|folder| name(folder.unwrap())).collect();
        names.sort();
        names
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn a_version_that_changed_the_library_gives_the_old_one_back() {
    let room = Room::new("back");
    let setup = &room.setup;
    assert!(matches!(
        setup.go_back().await,
        Err(SetupError::NotInstalled)
    ));
    let (one, first) = room.build("one", library::VERSION - 1);
    setup.install(&one, &first).await.unwrap();
    assert!(matches!(
        setup.go_back().await,
        Err(SetupError::NothingBefore)
    ));
    setup.at_sign_in(true).unwrap();
    assert_eq!(room.shown(), ("one".into(), true));
    room.note("before").await;

    // A copy that stopped halfway earlier is no obstacle.
    fs::create_dir_all(setup.programs.join("versions/unfinished/themes")).unwrap();
    let (two, second) = room.build("two", library::VERSION);
    setup.install(&two, &second).await.unwrap();
    setup.install(&two, &second).await.unwrap();
    assert_eq!(room.shown(), ("two".into(), true));
    assert_eq!(room.versions(), ["one", "two"]);
    room.note("after").await;

    // The older version restores its library itself, so this has to be the real program.
    let program = format!("media-center-setup{}", std::env::consts::EXE_SUFFIX);
    let program = setup.programs.join("versions/one").join(program);
    fs::copy(env!("CARGO_BIN_EXE_media-center-setup"), program).unwrap();
    setup.go_back().await.unwrap();
    assert_eq!(room.shown(), ("one".into(), true));
    assert_eq!(room.notes().await, ["before"]);
    let backups = fs::read_dir(setup.data.join("backups")).unwrap();
    let kept = backups.filter(|file| {
        let name = file.as_ref().unwrap().file_name();
        name.to_string_lossy().starts_with("replaced-")
    });
    assert!(kept.count() > 0, "the newer library is not lost");
}

/// The Media Center system holds one version, and the owner can go back to the system before.
#[tokio::test]
async fn an_older_system_gets_a_library_that_fits() {
    let room = Room::new("fit");
    let data = &room.setup.data;
    assert!(!setup::fit_library(data).await.unwrap());
    room.note("before").await;
    assert!(!setup::fit_library(data).await.unwrap());
    library::copy_before_upgrade(data).await.unwrap();
    room.note("after").await;
    let mut newer = Library::open(data).await.unwrap();
    let version = format!("PRAGMA user_version = {}", library::VERSION + 1);
    let changed = sqlx::raw_sql(sqlx::AssertSqlSafe(version)).execute(newer.database());
    changed.await.unwrap();
    drop(newer);
    // That system made a copy of its own library later.
    let copy = format!("backups/library-v{}-{}.db", library::VERSION + 1, i64::MAX);
    fs::write(data.join(copy), "newer").unwrap();

    assert!(setup::fit_library(data).await.unwrap());
    assert_eq!(room.notes().await, ["before"]);
    assert!(!setup::fit_library(data).await.unwrap());
}

#[tokio::test]
async fn a_version_with_the_same_library_keeps_what_happened_since() {
    let room = Room::new("same");
    let setup = &room.setup;
    for name in ["one", "two", "three"] {
        let (folder, version) = room.build(name, library::VERSION);
        setup.install(&folder, &version).await.unwrap();
        room.note(name).await;
    }
    assert_eq!(room.versions(), ["three", "two"], "one step back is enough");
    setup.go_back().await.unwrap();
    assert_eq!(room.shown(), ("two".into(), false));
    assert_eq!(room.notes().await, ["one", "three", "two"]);

    setup.remove().await.unwrap();
    assert!(setup.shortcuts.0.lock().unwrap().is_none());
    assert_eq!(room.notes().await.len(), 3, "the library stays");
}

#[tokio::test]
async fn the_tv_app_opens_at_sign_in_only_when_somebody_wants_that() {
    let room = Room::new("sign-in");
    let setup = &room.setup;
    let refused = setup.tv_at_sign_in(true);
    assert!(matches!(refused, Err(SetupError::NotInstalled)));
    let (one, first) = room.build("one", library::VERSION);
    setup.install(&one, &first).await.unwrap();
    assert_eq!(room.shown(), ("one".into(), false));

    setup.tv_at_sign_in(true).unwrap();
    assert!(room.opens_tv());
    let (two, second) = room.build("two", library::VERSION);
    setup.install(&two, &second).await.unwrap();
    assert_eq!(room.shown(), ("two".into(), true));
    assert!(room.opens_tv(), "an upgrade keeps the choice");
    setup.go_back().await.unwrap();
    assert!(room.opens_tv());
    setup.tv_at_sign_in(false).unwrap();
    assert_eq!(room.shown(), ("one".into(), false));

    // The green button and the tags work without the TV app.
    setup.at_sign_in(true).unwrap();
    setup.tv_at_sign_in(true).unwrap();
    setup.tv_at_sign_in(false).unwrap();
    assert_eq!(room.shown(), ("one".into(), true));
    assert!(!room.opens_tv());
    setup.tv_at_sign_in(true).unwrap();
    setup.at_sign_in(false).unwrap();
    assert_eq!(room.shown(), ("one".into(), false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_service_closes_first() {
    let room = Room::new("running");
    let setup = &room.setup;
    let (one, first) = room.build("one", library::VERSION);
    setup.install(&one, &first).await.unwrap();
    let options = Options {
        drives: Drives::new(Vec::new),
        // No test asks the real one.
        shared_site: SharedSite {
            files: "http://127.0.0.1:9".into(),
            api: "http://127.0.0.1:9".into(),
            repository: "nobody/nothing".into(),
        },
        ..Options::default()
    };
    let data = setup.data.clone();
    let service = tokio::spawn(async move { run(&data, Nothing, options).await });
    while !endpoint_file(&setup.data).exists() {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(is_running(&setup.data).unwrap());
    let (two, second) = room.build("two", library::VERSION);
    setup.install(&two, &second).await.unwrap();
    assert_eq!(service.await.unwrap().unwrap(), Some(()));
    assert_eq!(room.shown().0, "two");
}

#[tokio::test]
async fn half_a_download_is_refused() {
    let room = Room::new("half");
    let (one, first) = room.build("one", library::VERSION);
    fs::remove_file(one.join(format!("media-core{}", std::env::consts::EXE_SUFFIX))).unwrap();
    let refused = room.setup.install(&one, &first).await;
    assert!(matches!(refused, Err(SetupError::Incomplete)));
    assert!(!room.setup.programs.exists());
}

#[tokio::test]
async fn what_is_left_of_a_removed_version_is_replaced() {
    let room = Room::new("left");
    let (one, first) = room.build("one", library::VERSION);
    let left = room.setup.programs.join("versions/one");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join("LICENSE"), "from before").unwrap();
    room.setup.install(&one, &first).await.unwrap();
    assert_eq!(room.shown().0, "one");
    assert!(!left.join("LICENSE").exists());
}
