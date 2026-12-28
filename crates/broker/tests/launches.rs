//! Every way to start a game follows the same rules, and nothing starts twice.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex as Record;
use std::time::Duration;

use broker::{Broker, End, Launcher, Started};
use contracts::{Anchor, LaunchReceipt, LaunchRequest, LaunchState};
use domain::Id;
use library::{Installed, Library, LibraryError, Origin, Refusal, Settings};
use tokio::sync::{Mutex, oneshot};

/// Writes down what it was asked to start.
struct Recorder {
    started: Arc<Record<Vec<String>>>,
    answer: Answers,
    running: Running,
}

type Running = Arc<Record<Vec<oneshot::Sender<End>>>>;

#[derive(Clone, Copy)]
enum Answers {
    Running,
    HandedOff,
    No(&'static str),
}

impl Launcher for Recorder {
    async fn start(&self, copy: &Installed) -> Started {
        // Lets another request in, as a slow store client would.
        tokio::task::yield_now().await;
        self.started.lock().unwrap().push(copy.external_id.clone());
        match self.answer {
            Answers::Running => {
                let (tell, end) = oneshot::channel();
                self.running.lock().unwrap().push(tell);
                Started::Running(end)
            }
            Answers::HandedOff => Started::HandedOff,
            Answers::No(code) => Started::No(code),
        }
    }
}

struct Home {
    root: PathBuf,
    library: Arc<Mutex<Library>>,
    started: Arc<Record<Vec<String>>>,
    running: Running,
}

type Answer = Result<LaunchReceipt, Refusal>;

impl Home {
    /// `steel` has a classic edition from GOG, and a remake from GOG and Steam. `orbit` has one
    /// copy, and so has `lantern`, which is not installed.
    async fn new(name: &str) -> Self {
        let root =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let mut library = Library::open(&root).await.unwrap();
        let fill = "INSERT INTO profiles VALUES ('ann', 'Ann'), ('ben', 'Ben');
            INSERT INTO works (id, kind, title, sort_title) VALUES ('steel', 'game', 'S', 's'),
                ('orbit', 'game', 'O', 'o'), ('lantern', 'game', 'L', 'l');
            INSERT INTO editions VALUES ('classic', 'steel', 'Classic'), ('remake', 'steel', 'Remake'),
                ('orbit-e', 'orbit', 'O'), ('lantern-e', 'lantern', 'L');
            INSERT INTO sources (id, edition_id, work_id, provider, external_id) VALUES
                ('classic-gog', 'classic', 'steel', 'gog', 'classic-gog'),
                ('remake-gog', 'remake', 'steel', 'gog', 'remake-gog'),
                ('remake-steam', 'remake', 'steel', 'steam', 'remake-steam'),
                ('orbit-gog', 'orbit-e', 'orbit', 'gog', 'orbit-gog'),
                ('lantern-gog', 'lantern-e', 'lantern', 'gog', 'lantern-gog');
            INSERT INTO installations (id, source_id, root_ref, relative_path, available)
                SELECT 'i-' || id, id, 'games', id, id <> 'lantern-gog' FROM sources;";
        sqlx::raw_sql(fill)
            .execute(library.database())
            .await
            .unwrap();
        Self {
            root,
            library: Arc::new(Mutex::new(library)),
            started: Arc::default(),
            running: Arc::default(),
        }
    }

    async fn broker(&self, answer: Answers) -> Broker<Recorder> {
        let launcher = Recorder {
            started: self.started.clone(),
            answer,
            running: self.running.clone(),
        };
        Broker::new(self.library.clone(), launcher).await.unwrap()
    }

    async fn sql(&self, query: &'static str) {
        let mut library = self.library.lock().await;
        sqlx::raw_sql(query)
            .execute(library.database())
            .await
            .unwrap();
    }

    /// The program that was started last ends.
    async fn ends(&self, launch: &Id, end: End, expected: LaunchState) {
        let tell = self.running.lock().unwrap().pop().unwrap();
        tell.send(end).unwrap();
        for _ in 0..200 {
            let receipt = self.library.lock().await.launch(&id("ann"), launch).await;
            if receipt.unwrap().state == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the end was not recorded as {expected:?}");
    }

    fn started(&self) -> Vec<String> {
        std::mem::take(&mut self.started.lock().unwrap())
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn id(name: &str) -> Id {
    name.try_into().unwrap()
}

fn request(work: &str) -> LaunchRequest {
    LaunchRequest {
        work_id: id(work),
        edition_id: None,
        source_id: None,
        return_to: None,
        instead_of: None,
    }
}

async fn launch(
    broker: &Broker<Recorder>,
    key: &str,
    origin: Origin,
    request: &LaunchRequest,
) -> Answer {
    broker
        .launch(&id("ann"), key, origin, request)
        .await
        .unwrap()
}

/// The copies on offer that can start.
fn offered(answer: Answer) -> Vec<String> {
    let Err(Refusal::Choose(choices)) = answer else {
        panic!("{answer:?}");
    };
    choices
        .into_iter()
        .filter(|c| c.available)
        .map(|c| c.source_id.into())
        .collect()
}

const ORIGINS: [Origin; 4] = [
    Origin::Remote,
    Origin::History,
    Origin::Tag,
    Origin::Cartridge,
];

/// AC-2
#[tokio::test]
async fn every_entry_point_starts_the_same_copy() {
    let home = Home::new("entry-points").await;
    let broker = home.broker(Answers::Running).await;
    home.library
        .lock()
        .await
        .prefer(&id("ann"), &id("remake-steam"))
        .await
        .unwrap();
    for (index, origin) in ORIGINS.into_iter().enumerate() {
        let anchor = Anchor {
            route: "event".into(),
            work_id: id("steel"),
            role: "play".into(),
            history_id: Some(id("story")),
            revision: Some(1),
            event_id: Some(id(&format!("event-{index}"))),
            artifact_id: None,
            scroll: None,
        };
        let asked = LaunchRequest {
            return_to: Some(anchor.clone()),
            ..request("steel")
        };
        let receipt = launch(&broker, &format!("k{index}"), origin, &asked)
            .await
            .unwrap();
        assert_eq!(receipt.source_id, id("remake-steam"));
        assert_eq!(receipt.return_to, Some(anchor));
        home.ends(&receipt.id, End::Over, LaunchState::Ended).await;
    }
    assert_eq!(home.started(), ["remake-steam"; 4]);
}

/// AC-3
#[tokio::test]
async fn copies_are_offered_until_somebody_chooses() {
    let home = Home::new("choices").await;
    let broker = home.broker(Answers::HandedOff).await;
    let ann = id("ann");
    let answer = launch(&broker, "a", Origin::Remote, &request("steel")).await;
    assert_eq!(
        offered(answer),
        ["classic-gog", "remake-gog", "remake-steam"]
    );
    let answer = launch(&broker, "b", Origin::Remote, &request("lantern")).await;
    assert_eq!(offered(answer), [""; 0]);
    let answer = launch(&broker, "c", Origin::Remote, &request("missing")).await;
    assert_eq!(answer, Err(Refusal::NoSuchWork));
    launch(&broker, "d", Origin::Remote, &request("orbit"))
        .await
        .unwrap();
    assert_eq!(home.started(), ["orbit-gog"]);

    // Local copies first, but only when that leaves one.
    let settings = Settings { prefer_local: true };
    home.library
        .lock()
        .await
        .set_settings(&ann, &settings)
        .await
        .unwrap();
    let answer = launch(&broker, "e", Origin::Remote, &request("steel")).await;
    assert_eq!(offered(answer).len(), 3);
    let remake = LaunchRequest {
        edition_id: Some(id("remake")),
        ..request("steel")
    };
    launch(&broker, "f", Origin::Remote, &remake).await.unwrap();
    assert_eq!(home.started(), ["remake-gog"]);

    // A remembered copy that is gone is not swapped for another one.
    home.library
        .lock()
        .await
        .prefer(&ann, &id("remake-steam"))
        .await
        .unwrap();
    home.sql("UPDATE installations SET available = 0 WHERE source_id = 'remake-steam'")
        .await;
    let answer = launch(&broker, "g", Origin::Remote, &request("steel")).await;
    assert_eq!(offered(answer), ["classic-gog", "remake-gog"]);
    assert_eq!(home.started(), [""; 0]);
}

/// AC-22
#[tokio::test]
async fn an_event_never_starts_another_release_unasked() {
    let home = Home::new("editions").await;
    let broker = home.broker(Answers::Running).await;
    home.library
        .lock()
        .await
        .prefer(&id("ann"), &id("remake-gog"))
        .await
        .unwrap();
    let mut asked = LaunchRequest {
        edition_id: Some(id("classic")),
        ..request("steel")
    };
    let receipt = launch(&broker, "a", Origin::History, &asked).await.unwrap();
    assert_eq!(receipt.source_id, id("classic-gog"));
    home.ends(&receipt.id, End::Over, LaunchState::Ended).await;

    home.sql("UPDATE installations SET available = 0 WHERE source_id = 'classic-gog'")
        .await;
    let answer = launch(&broker, "b", Origin::History, &asked).await;
    assert_eq!(offered(answer), ["remake-gog", "remake-steam"]);
    asked.source_id = Some(id("remake-steam"));
    let receipt = launch(&broker, "c", Origin::History, &asked).await.unwrap();
    assert_eq!(receipt.source_id, id("remake-steam"));
    assert_eq!(home.started(), ["classic-gog", "remake-steam"]);
}

/// NFR-9
#[tokio::test]
async fn one_request_starts_once() {
    let home = Home::new("once").await;
    let broker = home.broker(Answers::Running).await;
    let orbit = request("orbit");
    // The same button twice, and a tag at the same moment.
    let (first, again, tag) = tokio::join!(
        launch(&broker, "a", Origin::Remote, &orbit),
        launch(&broker, "a", Origin::Remote, &orbit),
        launch(&broker, "t", Origin::Tag, &orbit),
    );
    let first = first.unwrap();
    assert_eq!(again.unwrap().id, first.id);
    assert_eq!(tag.unwrap().id, first.id);
    assert_eq!(home.started(), ["orbit-gog"]);
    let other = launch(&broker, "a", Origin::Remote, &request("steel")).await;
    assert_eq!(other, Err(Refusal::KeyReused));

    // Something else is on the screen.
    let mut steel = LaunchRequest {
        source_id: Some(id("classic-gog")),
        ..request("steel")
    };
    let Err(Refusal::Busy(playing)) = launch(&broker, "b", Origin::Tag, &steel).await else {
        panic!("nothing asked first");
    };
    assert_eq!(playing.id, first.id);
    steel.instead_of = Some(playing.id);
    launch(&broker, "c", Origin::Tag, &steel).await.unwrap();
    assert_eq!(home.started(), ["classic-gog"]);
    let left = home
        .library
        .lock()
        .await
        .launch(&id("ann"), &first.id)
        .await
        .unwrap();
    assert_eq!(left.state, LaunchState::Unknown);
}

#[tokio::test]
async fn a_store_client_that_never_reports_back_does_not_block_the_remote() {
    let home = Home::new("handed-off").await;
    let broker = home.broker(Answers::HandedOff).await;
    launch(&broker, "a", Origin::Remote, &request("orbit"))
        .await
        .unwrap();
    let classic = LaunchRequest {
        source_id: Some(id("classic-gog")),
        ..request("steel")
    };
    let tag = launch(&broker, "b", Origin::Tag, &classic).await;
    assert!(matches!(tag, Err(Refusal::Busy(_))));
    launch(&broker, "c", Origin::Remote, &classic)
        .await
        .unwrap();
    assert_eq!(home.started(), ["orbit-gog", "classic-gog"]);
}

#[tokio::test]
async fn a_restart_starts_nothing_again() {
    let home = Home::new("restart").await;
    let broker = home.broker(Answers::No("COPY_MISSING")).await;
    let failed = launch(&broker, "a", Origin::Remote, &request("orbit"))
        .await
        .unwrap();
    assert_eq!(failed.state, LaunchState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("COPY_MISSING"));
    assert_eq!(home.started(), ["orbit-gog"]);
    let mut library = home.library.lock().await;
    let again = library.advance(&failed.id, LaunchState::Ended, None).await;
    drop(library);
    assert!(matches!(again, Err(LibraryError::Transition(..))));

    home.sql(
        "INSERT INTO launch_intents (id, profile_id, idempotency_key, request_digest, origin,
             work_id, source_id, state, created_ms, updated_ms)
         SELECT 'l-' || value, 'ben', value, '', 'remote', 'orbit', 'orbit-gog', value, 1, 1
         FROM json_each('[\"reserved\", \"dispatching\", \"running\", \"ended\"]')",
    )
    .await;
    home.broker(Answers::Running).await;
    let mut library = home.library.lock().await;
    for (name, expected) in [
        ("l-reserved", LaunchState::Failed),
        ("l-dispatching", LaunchState::Unknown),
        ("l-running", LaunchState::Unknown),
        ("l-ended", LaunchState::Ended),
    ] {
        assert_eq!(
            library.launch(&id("ben"), &id(name)).await.unwrap().state,
            expected,
            "{name}"
        );
    }
    assert_eq!(home.started(), [""; 0]);
}

#[tokio::test]
async fn a_program_that_ends_at_once_may_still_be_running_the_game() {
    let home = Home::new("too-soon").await;
    let broker = home.broker(Answers::Running).await;
    let orbit = launch(&broker, "a", Origin::Tag, &request("orbit"))
        .await
        .unwrap();
    home.ends(&orbit.id, End::Unclear, LaunchState::Unknown)
        .await;
    // Something else starts without a question, and the end of the first one is still recorded.
    let steel = LaunchRequest {
        source_id: Some(id("classic-gog")),
        ..request("steel")
    };
    launch(&broker, "b", Origin::Tag, &steel).await.unwrap();
}

/// EC-16: a start that can't be written down doesn't happen.
#[tokio::test]
async fn nothing_starts_while_the_library_cannot_be_written() {
    let home = Home::new("read-only").await;
    let broker = home.broker(Answers::HandedOff).await;
    let profile = id("ann");
    let write = async |state: &'static str| {
        let mut library = home.library.lock().await;
        sqlx::raw_sql(state)
            .execute(library.database())
            .await
            .unwrap();
    };
    write("PRAGMA query_only = ON").await;
    for origin in [Origin::Remote, Origin::Tag] {
        let orbit = request("orbit");
        let asked = broker.launch(&profile, "a", origin, &orbit).await;
        asked.unwrap_err();
    }
    assert!(home.started().is_empty());
    write("PRAGMA query_only = OFF").await;
    launch(&broker, "a", Origin::Remote, &request("orbit"))
        .await
        .unwrap();
    assert_eq!(home.started(), ["orbit-gog"]);
}
