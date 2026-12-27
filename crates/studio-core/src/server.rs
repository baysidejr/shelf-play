//! The private connection. HTTP on a random loopback port, for this workspace only.
//!
//! | Request | Purpose |
//! |---|---|
//! | `POST /v1/session` | Trade the endpoint file's secret for a session token |
//! | `DELETE /v1/session` | End that session |
//! | `POST /v1/tools/{tool}` | Run a tool. The body is its arguments and the reply is its result |
//! | `GET /v1/projects` | List the projects for a project browser |
//! | `GET /v1/assets` | List the approved assets |
//! | `POST /v1/histories/check` | Check a history without saving it. The body holds its JSON as `text` |
//! | `GET /v1/changes?after=N` | Wait for changes by any client |
//!
//! Every reply is JSON with an `ok` field. A refused tool call is still HTTP 200.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path as FilePath, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::{Caller, StudioError, Workspace};

const MAX_BODY: usize = 1024 * 1024;
const MAX_NAME: usize = 100;
/// Shorter than common HTTP client timeouts.
const LONGEST_WAIT: Duration = Duration::from_secs(20);
/// How long to wait for a client once none are left.
const EMPTY_LIFE: Duration = Duration::from_secs(10);
const SESSION_LIFE: Duration = Duration::from_secs(60 * 60);

/// How clients find a running service. Only this user can read the file that holds it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Endpoint {
    pub address: SocketAddr,
    pub secret: String,
}

impl Endpoint {
    pub fn file(workspace: &FilePath) -> PathBuf {
        workspace.join("studio.endpoint.json")
    }

    pub fn read(workspace: &FilePath) -> std::io::Result<Self> {
        Ok(serde_json::from_slice(&std::fs::read(Self::file(
            workspace,
        ))?)?)
    }

    /// Replaces the file in one step, so that a client never reads half of it.
    fn publish(&self, workspace: &FilePath) -> std::io::Result<()> {
        use std::io::Write;

        let draft = workspace.join("studio.endpoint.tmp");
        match std::fs::remove_file(&draft) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let mut options = std::fs::File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&draft)?
            .write_all(&serde_json::to_vec(self)?)?;
        std::fs::rename(draft, Self::file(workspace))
    }
}

struct Session {
    caller: Caller,
    used: Instant,
}

struct Service {
    workspace: Workspace,
    endpoint: Endpoint,
    sessions: Mutex<HashMap<String, Session>>,
    last_request: Mutex<Instant>,
}

/// Serves the workspace until every client has left, or nobody has used it for `idle`.
pub async fn serve(
    workspace: Workspace,
    directory: &FilePath,
    idle: Duration,
) -> std::io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let endpoint = Endpoint {
        address: listener.local_addr()?,
        secret: random_token()?,
    };
    endpoint.publish(directory)?;
    let service = Arc::new(Service {
        workspace,
        endpoint,
        sessions: Mutex::default(),
        last_request: Mutex::new(Instant::now()),
    });
    let router = Router::new()
        .route("/v1/session", post(start_session).delete(end_session))
        .route("/v1/tools/{tool}", post(run_tool))
        .route("/v1/projects", get(projects))
        .route("/v1/assets", get(assets))
        .route("/v1/histories/check", post(check_history))
        .route("/v1/changes", get(changes))
        .fallback(async || refuse(StatusCode::NOT_FOUND, "NOT_FOUND", "There is nothing here."))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(from_fn_with_state(service.clone(), only_local_programs))
        .with_state(service.clone());
    tokio::select! {
        result = axum::serve(listener, router) => result,
        () = unused_for(&service, idle) => Ok(()),
    }
}

async fn unused_for(service: &Service, idle: Duration) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let empty = lock(&service.sessions).is_empty();
        let limit = if empty { idle.min(EMPTY_LIFE) } else { idle };
        if lock(&service.last_request).elapsed() >= limit {
            return;
        }
    }
}

/// Keeps web pages out. A page can reach a loopback port, but it always sends an origin or, after
/// DNS rebinding, the wrong host.
async fn only_local_programs(
    State(service): State<Arc<Service>>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    if host != Some(service.endpoint.address.to_string().as_str())
        || headers.contains_key(header::ORIGIN)
    {
        let message = "This service only answers programs on this computer.";
        return refuse(StatusCode::FORBIDDEN, "FORBIDDEN", message);
    }
    *lock(&service.last_request) = Instant::now();
    next.run(request).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    secret: String,
    caller: Caller,
}

async fn start_session(
    State(service): State<Arc<Service>>,
    body: Result<Json<Hello>, JsonRejection>,
) -> Response {
    let Json(hello) = match body {
        Ok(body) => body,
        Err(error) => return bad_body(&error),
    };
    // Comparing hashes keeps the time taken from revealing how much of a guess was right.
    if crate::document::digest(&hello.secret.into())
        != crate::document::digest(&service.endpoint.secret.as_str().into())
    {
        return unauthorized();
    }
    if hello.caller.name.is_empty() || hello.caller.name.len() > MAX_NAME {
        let message = "The caller name needs 1 to 100 bytes.";
        return refuse(StatusCode::BAD_REQUEST, "INVALID_ARGUMENTS", message);
    }
    let Ok(token) = random_token() else {
        let message = "This computer could not make a session token.";
        return refuse(StatusCode::INTERNAL_SERVER_ERROR, "NO_TOKEN", message);
    };
    let session = Session {
        caller: hello.caller,
        used: Instant::now(),
    };
    let mut sessions = lock(&service.sessions);
    sessions.retain(|_, session| session.used.elapsed() < SESSION_LIFE);
    sessions.insert(token.clone(), session);
    let latest = service.workspace.latest_change();
    Json(json!({"ok": true, "token": token, "latest": latest})).into_response()
}

async fn end_session(State(service): State<Arc<Service>>, headers: HeaderMap) -> Response {
    let ended = bearer(&headers).and_then(|token| lock(&service.sessions).remove(token));
    match ended {
        Some(_) => Json(json!({"ok": true})).into_response(),
        None => unauthorized(),
    }
}

async fn run_tool(
    State(service): State<Arc<Service>>,
    Path(tool): Path<String>,
    headers: HeaderMap,
    body: Result<Json<Value>, JsonRejection>,
) -> Response {
    let Some(caller) = service.caller(&headers) else {
        return unauthorized();
    };
    let Json(arguments) = match body {
        Ok(body) => body,
        Err(error) => return bad_body(&error),
    };
    // Finishes even if the client goes away. The client then learns the result by retrying.
    let work = async move { service.workspace.call(&caller, &tool, arguments).await };
    match tokio::spawn(work).await {
        Ok(Ok(result)) => Json(result).into_response(),
        Ok(Err(error)) => envelope(StatusCode::OK, &error),
        Err(_) => {
            let message = "The service failed. Retry with the same operation ID.";
            refuse(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", message)
        }
    }
}

#[derive(Deserialize)]
struct Since {
    after: i64,
}

async fn projects(State(service): State<Arc<Service>>, headers: HeaderMap) -> Response {
    if let Err(refusal) = service.reader(&headers) {
        return refusal;
    }
    match service.workspace.projects().await {
        Ok(projects) => Json(json!({"ok": true, "projects": projects})).into_response(),
        Err(error) => envelope(StatusCode::OK, &error),
    }
}

async fn assets(State(service): State<Arc<Service>>, headers: HeaderMap) -> Response {
    if let Err(refusal) = service.reader(&headers) {
        return refusal;
    }
    match service.workspace.assets() {
        Ok(assets) => Json(json!({"ok": true, "assets": assets})).into_response(),
        Err(error) => envelope(StatusCode::OK, &error),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Import {
    text: String,
}

async fn check_history(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    body: Result<Json<Import>, JsonRejection>,
) -> Response {
    if let Err(refusal) = service.reader(&headers) {
        return refusal;
    }
    match body {
        Ok(Json(import)) => {
            let mut reply = json!(crate::import::check(&import.text));
            reply["ok"] = true.into();
            Json(reply).into_response()
        }
        Err(error) => bad_body(&error),
    }
}

async fn changes(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    Query(since): Query<Since>,
) -> Response {
    if let Err(refusal) = service.reader(&headers) {
        return refusal;
    }
    let wait = service.workspace.changes_after(since.after);
    match tokio::time::timeout(LONGEST_WAIT, wait).await {
        Ok(Ok(changes)) => Json(json!({"ok": true, "changes": changes})).into_response(),
        Ok(Err(error)) => envelope(StatusCode::OK, &error),
        Err(_) => Json(json!({"ok": true, "changes": []})).into_response(),
    }
}

impl Service {
    fn caller(&self, headers: &HeaderMap) -> Option<Caller> {
        let mut sessions = lock(&self.sessions);
        let session = sessions.get_mut(bearer(headers)?)?;
        if session.used.elapsed() >= SESSION_LIFE {
            return None;
        }
        session.used = Instant::now();
        Some(session.caller.clone())
    }

    fn reader(&self, headers: &HeaderMap) -> Result<(), Response> {
        let caller = self.caller(headers).ok_or_else(unauthorized)?;
        if caller.grants.contains(&crate::Grant::Read) {
            return Ok(());
        }
        let error = StudioError::new("FORBIDDEN", "This needs the read grant.");
        Err(envelope(StatusCode::OK, &error))
    }
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value.strip_prefix("Bearer ")
}

fn unauthorized() -> Response {
    let message = "Start a session with the secret in the endpoint file.";
    refuse(StatusCode::UNAUTHORIZED, "NO_SESSION", message)
}

fn bad_body(error: &JsonRejection) -> Response {
    let code = match error.status() {
        StatusCode::PAYLOAD_TOO_LARGE => "TOO_LARGE",
        _ => "INVALID_ARGUMENTS",
    };
    refuse(error.status(), code, &error.body_text())
}

fn refuse(status: StatusCode, code: &str, message: &str) -> Response {
    envelope(status, &StudioError::new(code, message))
}

fn envelope(status: StatusCode, error: &StudioError) -> Response {
    let mut body = json!(error);
    body["ok"] = false.into();
    (status, Json(body)).into_response()
}

fn random_token() -> std::io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Nothing panics while holding these locks halfway through a change.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
