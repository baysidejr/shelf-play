//! Brings the TV app to the front, or starts it when it is closed. Exactly one is shown, and
//! whatever else runs on this computer is left alone.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use contracts::HomeResult;
use library::{Library, LibraryError};
use loopback::Endpoint;
use serde::{Deserialize, Serialize};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc, watch};
use tokio::time::{Instant, sleep, timeout};

use crate::log::Log;
use crate::{Failure, endpoint_file};

/// An open TV app asks for news again at once, so this is long even for a busy computer.
const ANSWER: Duration = Duration::from_secs(3);
const REQUEST: Duration = Duration::from_secs(10);
/// A TV app that was just started needs a moment to open its window.
const OPENING: Duration = Duration::from_secs(10);
/// `godot/tv/live.gd` gives its window this title.
pub const TITLE: &str = "Media Center";

/// How to start the TV app. The app itself writes this whenever it opens.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TvApp {
    program: PathBuf,
    arguments: Vec<String>,
}

fn tv_app(data: &Path) -> std::io::Result<TvApp> {
    Ok(serde_json::from_slice(&std::fs::read(
        data.join("tv.json"),
    )?)?)
}

/// Says how the TV app of a finished build starts, before it was opened there.
pub fn tell_tv_app(data: &Path, program: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(data)?;
    let app = TvApp {
        program: program.into(),
        arguments: vec!["--".into(), format!("--data={}", data.display())],
    };
    std::fs::write(data.join("tv.json"), serde_json::to_vec(&app)?)
}

pub fn is_set_up(data: &Path) -> bool {
    tv_app(data).is_ok_and(|app| app.program.is_file())
}

pub struct Home {
    data: PathBuf,
    /// The newest event that a TV app has seen.
    heard: watch::Sender<i64>,
    /// The TV app, if this service started it. The lock makes a second press wait for the first.
    started: Mutex<Option<Child>>,
    button: OnceLock<()>,
    log: Arc<Log>,
}

impl Home {
    pub fn new(data: &Path, log: Arc<Log>) -> Self {
        Self {
            data: data.into(),
            heard: watch::Sender::new(0),
            started: Mutex::new(None),
            button: OnceLock::new(),
            log,
        }
    }

    /// Whether this service hears the remote's Home button.
    pub fn has_button(&self) -> bool {
        self.button.get().is_some()
    }

    /// Answers each press of the remote's Home button from now on.
    pub async fn listen(&self, library: &Mutex<Library>) {
        let (press, mut presses) = mpsc::unbounded_channel();
        // Nobody listens any more once this service closes.
        let result = desktop::on_home_button(move || {
            let _ = press.send(());
        });
        if let Err(error) = result {
            self.log.problem("the remote's Home button", &error);
            return;
        }
        let _ = self.button.set(());
        while presses.recv().await.is_some() {
            if let Err(error) = self.bring_up(library).await {
                self.log.problem("the Home button", &error);
            }
        }
    }

    /// Shows the TV app, in front of whatever else is on the screen.
    pub async fn bring_up(&self, library: &Mutex<Library>) -> Result<HomeResult, HomeError> {
        let result = self.show(library).await?;
        tokio::spawn(put_in_front());
        Ok(result)
    }

    /// Notes that a TV app is there and has read this far.
    pub fn heard(&self, seq: i64) {
        self.heard.send_if_modified(|last| {
            let newer = seq > *last;
            *last = seq.max(*last);
            newer
        });
    }

    async fn show(&self, library: &Mutex<Library>) -> Result<HomeResult, HomeError> {
        let mut started = self.started.lock().await;
        let asked = library.lock().await.ask_home().await?;
        // One that is still starting reads its first news in a moment, and is on the way anyway.
        if let Some(app) = started.as_mut()
            && app.try_wait()?.is_none()
        {
            return Ok(HomeResult::Shown);
        }
        let mut heard = self.heard.subscribe();
        if timeout(ANSWER, heard.wait_for(|seq| *seq >= asked))
            .await
            .is_ok_and(|seen| seen.is_ok())
        {
            return Ok(HomeResult::Shown);
        }
        let app = tv_app(&self.data).map_err(|error| match error.kind() {
            ErrorKind::NotFound => HomeError::NotSetUp,
            _ => error.into(),
        })?;
        let child = Command::new(app.program)
            .args(app.arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        *started = Some(child);
        Ok(HomeResult::Started)
    }
}

/// Windows gives this right to the program that got the key press, so the Home command and the
/// service both try.
pub async fn put_in_front() {
    let deadline = Instant::now() + OPENING;
    while Instant::now() < deadline {
        let result = tokio::task::spawn_blocking(|| desktop::bring_to_front(TITLE)).await;
        match result {
            Ok(Ok(false)) => sleep(Duration::from_millis(100)).await,
            Ok(Err(error)) => return eprintln!("media-core: {error}"),
            _ => return,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HomeError {
    #[error("open the TV app once by hand, so that this service learns where it is")]
    NotSetUp,
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("the TV app could not be started: {0}")]
    Io(#[from] Error),
}

/// Asks the service that has this folder. `None` means that none answers.
pub async fn ask_home(data: &Path) -> Result<Option<HomeResult>, Failure> {
    let reply = ask(data, "home").await?;
    Ok(match reply {
        Some(reply) => Some(reply.json().await?),
        None => None,
    })
}

/// Closes the TV app and the service that has this folder. `false` means that none answers.
pub async fn ask_to_quit(data: &Path) -> Result<bool, Failure> {
    Ok(ask(data, "quit").await?.is_some())
}

async fn ask(data: &Path, what: &str) -> Result<Option<reqwest::Response>, Failure> {
    let Ok(endpoint) = Endpoint::read(&endpoint_file(data)) else {
        return Ok(None);
    };
    let client = reqwest::Client::builder().no_proxy().timeout(REQUEST);
    let request = client
        .build()?
        .post(format!("http://{}/v1/{what}", endpoint.address))
        .json(&contracts::Hello {
            secret: endpoint.secret,
            version: contracts::API_VERSION,
        });
    let reply = match request.send().await {
        Ok(reply) => reply,
        Err(error) if error.is_connect() => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    // Another program can have the address of a service that is gone.
    if reply.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    if reply.status().is_success() {
        return Ok(Some(reply));
    }
    let problem: contracts::Problem = reply.json().await?;
    Err(problem.message.into())
}
