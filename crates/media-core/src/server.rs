//! The private connection of the TV app. HTTP on a random loopback port, for this user only.
//!
//! | Request | Purpose |
//! |---|---|
//! | `POST /v1/session` | Trade the endpoint file's secret for a token that belongs to a profile |
//! | `DELETE /v1/session` | End that session |
//! | `GET /v1/bootstrap` | The profile, and where to start reading events |
//! | `GET /v1/library` | A page of titles. Takes `kind`, `provider`, `available`, `query`, `cursor` and `limit` |
//! | `GET /v1/recent` | What the profile played last |
//! | `GET /v1/works/{id}` | A title with its editions and copies |
//! | `GET /v1/works/{id}/history` | Its history with the profile's place, or null |
//! | `POST /v1/history/{id}/progress` | Remember that an event was read |
//! | `GET /v1/assets/{id}` | A picture |
//! | `POST /v1/launches` | Start a title. Needs an `Idempotency-Key` header |
//! | `GET /v1/launches/{id}` | What became of a launch |
//! | `GET /v1/events?epoch=E&after=N` | Wait for changes |

use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use broker::{Broker, Launcher};
use contracts::{API_VERSION, Changes, HistoryPage, LaunchRequest, Problem, WorkPage, WorkView};
use domain::{Id, Provider, WorkKind};
use library::{Cursor, Filter, Library, LibraryError, Origin, Refusal};
use loopback::{Endpoint, Sessions};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

const MAX_BODY: usize = 64 * 1024;
const MAX_KEY: usize = 100;
const PAGE: usize = 50;
const RECENT: usize = 20;
/// Shorter than common HTTP client timeouts.
const LONGEST_WAIT: Duration = Duration::from_secs(20);

struct Service<L> {
    library: Arc<Mutex<Library>>,
    broker: Broker<L>,
    endpoint: Endpoint,
    sessions: Sessions<Id>,
}

type Shared<L> = State<Arc<Service<L>>>;
type Reply<T> = Result<Json<T>, Refused>;

pub fn router<L: Launcher + 'static>(
    library: Arc<Mutex<Library>>,
    broker: Broker<L>,
    endpoint: Endpoint,
) -> Router {
    let service = Arc::new(Service {
        library,
        broker,
        endpoint,
        sessions: Sessions::default(),
    });
    Router::new()
        .route("/v1/session", post(start_session).delete(end_session))
        .route("/v1/bootstrap", get(bootstrap))
        .route("/v1/library", get(browse))
        .route("/v1/recent", get(recent))
        .route("/v1/works/{id}", get(work))
        .route("/v1/works/{id}/history", get(history))
        .route("/v1/history/{id}/progress", post(progress))
        .route("/v1/assets/{id}", get(picture))
        .route("/v1/launches", post(launch))
        .route("/v1/launches/{id}", get(launched))
        .route("/v1/events", get(events))
        .fallback(async || Refused::not_found())
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(from_fn_with_state(service.clone(), only_local_programs))
        .with_state(service)
}

struct Refused(StatusCode, Box<Problem>);

impl Refused {
    fn new(status: StatusCode, code: &str, message: impl Into<String>) -> Self {
        let problem = Problem {
            code: code.into(),
            message: message.into(),
            retryable: status.is_server_error(),
            choices: None,
            playing: None,
        };
        Self(status, Box::new(problem))
    }

    fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", "There is nothing here.")
    }

    fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "INVALID_INPUT", message)
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        (self.0, Json(self.1)).into_response()
    }
}

impl From<LibraryError> for Refused {
    fn from(error: LibraryError) -> Self {
        match error {
            LibraryError::NotFound => Self::not_found(),
            LibraryError::StalePage => {
                Self::new(StatusCode::CONFLICT, "STALE_GENERATION", error.to_string())
            }
            // The text can hold a path or a title, so it stays in this program's own output.
            error => {
                eprintln!("media-core: {error}");
                let message = "The library could not be used.";
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "LIBRARY", message)
            }
        }
    }
}

impl From<JsonRejection> for Refused {
    fn from(error: JsonRejection) -> Self {
        Self::new(error.status(), "INVALID_INPUT", error.body_text())
    }
}

impl From<QueryRejection> for Refused {
    fn from(error: QueryRejection) -> Self {
        Self::invalid(error.body_text())
    }
}

/// The profile behind the token. A client cannot name another one.
struct Caller(Id);

impl<L: Launcher + 'static> FromRequestParts<Arc<Service<L>>> for Caller {
    type Rejection = Refused;

    async fn from_request_parts(
        parts: &mut Parts,
        service: &Arc<Service<L>>,
    ) -> Result<Self, Refused> {
        let caller = service.sessions.caller(&parts.headers);
        caller.map(Self).ok_or_else(no_session)
    }
}

fn no_session() -> Refused {
    let message = "Start a session with the secret in the endpoint file.";
    Refused::new(StatusCode::UNAUTHORIZED, "NO_SESSION", message)
}

fn id(text: String) -> Result<Id, Refused> {
    Id::try_from(text).map_err(|_| Refused::not_found())
}

async fn only_local_programs<L: Launcher + 'static>(
    State(service): Shared<L>,
    request: Request,
    next: Next,
) -> Response {
    if !service.endpoint.is_local(request.headers()) {
        let message = "This service only answers programs on this computer.";
        return Refused::new(StatusCode::FORBIDDEN, "FORBIDDEN", message).into_response();
    }
    next.run(request).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    secret: String,
    version: u32,
}

async fn start_session<L: Launcher + 'static>(
    State(service): Shared<L>,
    body: Result<Json<Hello>, JsonRejection>,
) -> Reply<Value> {
    let Json(hello) = body?;
    if !service.endpoint.accepts(&hello.secret) {
        return Err(no_session());
    }
    if hello.version != API_VERSION {
        let message = "The TV app and the service come from different versions.";
        return Err(Refused::new(StatusCode::CONFLICT, "VERSION", message));
    }
    let profile = service.library.lock().await.first_profile().await?;
    let token = service.sessions.start(profile).map_err(LibraryError::Io)?;
    Ok(Json(json!({ "token": token })))
}

async fn end_session<L: Launcher + 'static>(
    State(service): Shared<L>,
    headers: HeaderMap,
) -> Result<StatusCode, Refused> {
    if service.sessions.end(&headers) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(no_session())
    }
}

async fn bootstrap<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
) -> Reply<contracts::Snapshot> {
    let snapshot = service.library.lock().await.snapshot(&profile).await?;
    Ok(Json(snapshot))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Browse {
    kind: Option<WorkKind>,
    /// Names separated by commas.
    provider: Option<String>,
    #[serde(default)]
    available: bool,
    #[serde(default)]
    query: String,
    cursor: Option<String>,
    limit: Option<usize>,
}

async fn browse<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    query: Result<Query<Browse>, QueryRejection>,
) -> Reply<WorkPage> {
    let Query(asked) = query?;
    let names = asked.provider.iter().flat_map(|list| list.split(','));
    let providers = names
        .map(|name| serde_json::from_value::<Provider>(name.into()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Refused::invalid(error.to_string()))?;
    let filter = Filter {
        kind: asked.kind,
        providers,
        available: asked.available,
        query: asked.query,
    };
    let after: Option<Cursor> = match asked.cursor {
        Some(text) => {
            let bytes = BASE64_URL_SAFE_NO_PAD.decode(text).unwrap_or_default();
            let cursor = serde_json::from_slice(&bytes);
            Some(cursor.map_err(|_| Refused::invalid("The cursor is not one of ours."))?)
        }
        None => None,
    };
    let limit = asked.limit.unwrap_or(PAGE);
    if !(1..=100).contains(&limit) {
        return Err(Refused::invalid("The limit is 1 to 100."));
    }
    let mut library = service.library.lock().await;
    let page = library.browse(&filter, after.as_ref(), limit).await?;
    let next = page.next.map(|next| serde_json::to_vec(&next)).transpose();
    let next = next.map_err(LibraryError::Json)?;
    Ok(Json(WorkPage {
        cards: page.cards,
        generation: page.generation.to_string(),
        next: next.map(|next| BASE64_URL_SAFE_NO_PAD.encode(next)),
    }))
}

async fn recent<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
) -> Reply<Vec<contracts::WorkCard>> {
    let mut library = service.library.lock().await;
    Ok(Json(library.recent(&profile, RECENT).await?))
}

async fn work<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(work): Path<String>,
) -> Reply<WorkView> {
    let mut library = service.library.lock().await;
    let found = library.work(&id(work)?, &profile).await?;
    let (card, detail) = found.ok_or_else(Refused::not_found)?;
    Ok(Json(WorkView { card, detail }))
}

async fn history<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(work): Path<String>,
) -> Reply<Option<HistoryPage>> {
    let work = id(work)?;
    let mut library = service.library.lock().await;
    let reading = library.history_of(&work, &profile).await?;
    if reading.is_none() && library.work(&work, &profile).await?.is_none() {
        return Err(Refused::not_found());
    }
    Ok(Json(reading.map(|reading| HistoryPage {
        history_id: reading.history,
        revision: reading.revision,
        view: reading.view,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    revision: u32,
    event_id: Id,
}

async fn progress<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(history): Path<String>,
    body: Result<Json<Read>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(read) = body?;
    let mut library = service.library.lock().await;
    library
        .mark_read(&profile, &id(history)?, read.revision, &read.event_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn picture<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(asset): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Refused> {
    let picture = service.library.lock().await.picture(&id(asset)?).await?;
    // The name of the content, so a picture that a client has never changes.
    let tag = format!("\"{}\"", picture.digest);
    let known = headers.get(header::IF_NONE_MATCH);
    if known.is_some_and(|known| known.as_bytes() == tag.as_bytes()) {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let bytes = tokio::fs::read(&picture.file).await;
    let bytes = bytes.map_err(|_| Refused::not_found())?;
    let headers = [
        (header::CONTENT_TYPE, picture.media_type),
        (header::ETAG, tag),
    ];
    Ok((headers, bytes).into_response())
}

async fn launch<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    headers: HeaderMap,
    body: Result<Json<LaunchRequest>, JsonRejection>,
) -> Result<Response, Refused> {
    let Json(request) = body?;
    let key = headers
        .get("Idempotency-Key")
        .and_then(|key| key.to_str().ok());
    let key = key
        .filter(|key| (1..=MAX_KEY).contains(&key.len()))
        .ok_or_else(|| Refused::invalid("The Idempotency-Key header needs 1 to 100 characters."))?
        .to_owned();
    // The TV app is the only client. Tags and cartridges reach the broker from inside.
    let origin = match request.return_to {
        Some(ref anchor) if anchor.event_id.is_some() => Origin::History,
        _ => Origin::Remote,
    };
    // Finishes even if the client goes away. It learns the result by asking again.
    let work = async move {
        service
            .broker
            .launch(&profile, &key, origin, &request)
            .await
    };
    let answer = tokio::spawn(work).await.map_err(|_| {
        let message = "The service failed. Ask again with the same key.";
        Refused::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", message)
    })??;
    let conflict = |code, message: &str| Refused::new(StatusCode::CONFLICT, code, message);
    Err(match answer {
        Ok(receipt) => return Ok((StatusCode::ACCEPTED, Json(receipt)).into_response()),
        Err(Refusal::NoSuchWork) => Refused::not_found(),
        Err(Refusal::KeyReused) => conflict("KEY_REUSED", "This key belongs to another request."),
        Err(Refusal::Choose(choices)) => {
            let mut refused = conflict("SOURCE_CHOICE", "Somebody has to choose a copy.");
            refused.1.choices = Some(choices);
            refused
        }
        Err(Refusal::Busy(playing)) => {
            let mut refused = conflict("BUSY", "Something else is being played.");
            refused.1.playing = Some(playing);
            refused
        }
    })
}

async fn launched<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(launch): Path<String>,
) -> Reply<contracts::LaunchReceipt> {
    let mut library = service.library.lock().await;
    Ok(Json(library.launch(&profile, &id(launch)?).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Since {
    epoch: String,
    after: i64,
}

async fn events<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    query: Result<Query<Since>, QueryRejection>,
) -> Reply<Changes> {
    let Query(Since { epoch, after }) = query?;
    if after < 0 {
        return Err(Refused::invalid("Events count from 0."));
    }
    let deadline = tokio::time::Instant::now() + LONGEST_WAIT;
    // Before the first look, so that nothing slips in between.
    let mut changed = service.library.lock().await.watch();
    loop {
        let mut library = service.library.lock().await;
        let changes = library.changes_after(&profile, &epoch, after).await?;
        drop(library);
        let nothing = matches!(&changes, Changes::Events { events, .. } if events.is_empty());
        if !nothing {
            return Ok(Json(changes));
        }
        // An error means that the library is gone, and so is this service.
        match tokio::time::timeout_at(deadline, changed.changed()).await {
            Ok(Ok(())) => {}
            _ => return Ok(Json(changes)),
        }
    }
}
