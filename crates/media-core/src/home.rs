//! Brings the TV app to the front, or starts it when it is closed. Exactly one is shown, and
//! whatever else runs on this computer is left alone.

use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use contracts::HomeResult;
use library::{Library, LibraryError};
use loopback::Endpoint;
use serde::Deserialize;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, watch};
use tokio::time::timeout;

use crate::{Failure, endpoint_file};

/// An open TV app asks for news again at once, so this is long even for a busy computer.
const ANSWER: Duration = Duration::from_secs(3);
const REQUEST: Duration = Duration::from_secs(10);

/// How to start the TV app. The app itself writes this whenever it opens.
#[derive(Debug, Deserialize)]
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

pub fn is_set_up(data: &Path) -> bool {
    tv_app(data).is_ok_and(|app| app.program.is_file())
}

pub struct Home {
    data: PathBuf,
    /// The newest event that a TV app has seen.
    heard: watch::Sender<i64>,
    /// The TV app, if this service started it. The lock makes a second press wait for the first.
    started: Mutex<Option<Child>>,
}

impl Home {
    pub fn new(data: &Path) -> Self {
        Self {
            data: data.into(),
            heard: watch::Sender::new(0),
            started: Mutex::new(None),
        }
    }

    /// Notes that a TV app is there and has read this far.
    pub fn heard(&self, seq: i64) {
        self.heard.send_if_modified(|last| {
            let newer = seq > *last;
            *last = seq.max(*last);
            newer
        });
    }

    pub async fn show(&self, library: &Mutex<Library>) -> Result<HomeResult, HomeError> {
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
    let Ok(endpoint) = Endpoint::read(&endpoint_file(data)) else {
        return Ok(None);
    };
    let client = reqwest::Client::builder().no_proxy().timeout(REQUEST);
    let request = client
        .build()?
        .post(format!("http://{}/v1/home", endpoint.address))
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
        return Ok(Some(reply.json().await?));
    }
    let problem: contracts::Problem = reply.json().await?;
    Err(problem.message.into())
}
