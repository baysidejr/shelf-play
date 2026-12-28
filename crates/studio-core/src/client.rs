//! Finds or starts the authoring service for a workspace and talks to it.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use loopback::Endpoint;
use reqwest::RequestBuilder;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::server::endpoint_file;
use crate::{Asset, Caller, Notice, Project, StudioError};

const START_LIMIT: Duration = Duration::from_secs(10);
const REPLY_LIMIT: Duration = Duration::from_secs(30);

pub struct Client {
    http: reqwest::Client,
    base: String,
    token: String,
    /// The newest change when the session began. Pass it to `changes_after`.
    pub latest: i64,
}

#[derive(Deserialize)]
struct Session {
    token: String,
    latest: i64,
}

#[derive(Deserialize)]
struct Changes {
    changes: Vec<Notice>,
}

#[derive(Deserialize)]
struct Projects {
    projects: Vec<Project>,
}

#[derive(Deserialize)]
struct Assets {
    assets: Vec<Asset>,
}

impl Client {
    /// Connects to the running service. If there is none, runs `service` to start it, adding the
    /// workspace to its arguments.
    pub async fn connect(
        workspace: &Path,
        mut service: Command,
        caller: &Caller,
    ) -> Result<Self, StudioError> {
        let deadline = Instant::now() + START_LIMIT;
        let mut started = false;
        loop {
            // A file left behind by a crash has an address that no longer answers.
            if let Ok(endpoint) = Endpoint::read(&endpoint_file(workspace)) {
                match Self::join(&endpoint, caller).await {
                    Err(error) if error.retryable || error.code == "NO_SESSION" => {}
                    joined => return joined,
                }
            }
            if !started {
                // If another client starts one first, this one exits and both share the other.
                service
                    .arg("--workspace")
                    .arg(workspace)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|error| unreachable(&error))?;
                started = true;
            }
            if Instant::now() > deadline {
                return Err(unreachable(&"it did not start in time"));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn join(endpoint: &Endpoint, caller: &Caller) -> Result<Self, StudioError> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(REPLY_LIMIT)
            .build()
            .map_err(|error| unreachable(&error))?;
        let base = format!("http://{}/v1", endpoint.address);
        let hello = json!({"secret": endpoint.secret, "caller": caller});
        let request = http.post(format!("{base}/session")).json(&hello);
        let session: Session = send(request).await?;
        Ok(Self {
            http,
            base,
            token: session.token,
            latest: session.latest,
        })
    }

    pub async fn call(&self, tool: &str, arguments: &Value) -> Result<Value, StudioError> {
        let request = self.http.post(format!("{}/tools/{tool}", self.base));
        send(request.bearer_auth(&self.token).json(arguments)).await
    }

    pub async fn projects(&self) -> Result<Vec<Project>, StudioError> {
        let request = self.http.get(format!("{}/projects", self.base));
        let reply: Projects = send(request.bearer_auth(&self.token)).await?;
        Ok(reply.projects)
    }

    pub async fn assets(&self) -> Result<Vec<Asset>, StudioError> {
        let request = self.http.get(format!("{}/assets", self.base));
        let reply: Assets = send(request.bearer_auth(&self.token)).await?;
        Ok(reply.assets)
    }

    /// Waits for changes by any client. Returns none if nothing happens for a while.
    pub async fn changes_after(&self, sequence: i64) -> Result<Vec<Notice>, StudioError> {
        let request = self
            .http
            .get(format!("{}/changes?after={sequence}", self.base));
        let reply: Changes = send(request.bearer_auth(&self.token)).await?;
        Ok(reply.changes)
    }

    /// Ends the session, so that its token stops working at once.
    pub async fn close(self) -> Result<(), StudioError> {
        let request = self.http.delete(format!("{}/session", self.base));
        send::<Value>(request.bearer_auth(&self.token)).await?;
        Ok(())
    }
}

async fn send<T: DeserializeOwned>(request: RequestBuilder) -> Result<T, StudioError> {
    let reply = request.send().await.map_err(|error| unreachable(&error))?;
    let body: Value = reply.json().await.map_err(|error| unreachable(&error))?;
    let parsed = if body["ok"] == true {
        serde_json::from_value(body).map(Ok)
    } else {
        serde_json::from_value(body).map(Err)
    };
    parsed.map_err(|error| unreachable(&error))?
}

fn unreachable(error: &dyn std::fmt::Display) -> StudioError {
    StudioError {
        retryable: true,
        ..StudioError::new(
            "SERVICE_UNREACHABLE",
            format!("The authoring service did not answer: {error}"),
        )
    }
}
