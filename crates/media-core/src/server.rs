//! The private connection of the TV app. HTTP on a random loopback port, for this user only.
//!
//! | Request | Purpose |
//! |---|---|
//! | `POST /v1/session` | Trade the endpoint file's secret for a token that belongs to a profile |
//! | `DELETE /v1/session` | End that session |
//! | `POST /v1/home` | Bring up the TV app. Takes the secret, as it comes from outside the TV app |
//! | `POST /v1/quit` | Close the TV app and this service, for an upgrade. Takes the secret too |
//! | `GET /v1/bootstrap` | The profile, and where to start reading events |
//! | `GET`, `PUT /v1/choices` | The player for films, and whether the TV app opens at sign-in |
//! | `GET /v1/keys` | Which keys for services on the internet are there. Never the keys themselves |
//! | `PUT /v1/keys/{name}` | Keep a key, or take it away, and ask its service whether it takes it |
//! | `POST /v1/keys/{name}/check` | Ask the service again |
//! | `GET`, `POST /v1/folders` | The folders with games and films, and add one |
//! | `DELETE /v1/folders/{name}` | Take a folder off the list. Nothing in it changes |
//! | `GET /v1/capabilities` | What works on this computer, and why the rest does not |
//! | `GET`, `POST /v1/protected-discs` | Whether our own system plays discs with copy protection |
//! | `PUT /v1/protected-discs/key` | Give MakeMKV the owner's key. It keeps that itself |
//! | `GET`, `POST /v1/computer` | The version of our own system, and sleep, restart or update it |
//! | `GET`, `POST /v1/wifi` | The networks around our own system. Connect to one, or forget it |
//! | `GET`, `POST /v1/bluetooth` | The controllers and headphones around it. Pair one, or forget it |
//! | `GET`, `POST /v1/sound` | Where its sound goes, and how loud it is |
//! | `GET`, `POST`, `DELETE /v1/behind` | The game or program behind the TV app on our own system. Return to it, or close it |
//! | `GET`, `POST /v1/accounts` | The accounts at GOG and Steam, and their games. Install, update or remove one |
//! | `POST`, `DELETE /v1/accounts/{store}` | Open a store's own sign-in, or forget it |
//! | `POST /v1/steam` | Open Steam for a person with a controller |
//! | `GET /v1/library` | A page of titles. Takes `kind`, `provider`, `available`, `hidden`, `query`, `cursor` and `limit` |
//! | `GET /v1/recent` | What the profile played last |
//! | `GET /v1/works/{id}` | A title with its editions and copies |
//! | `GET /v1/works/{id}/history` | Its history with the profile's place, or null |
//! | `POST /v1/works/{id}/facts` | Ask the stores and collections again what they know about a title |
//! | `PUT /v1/works/{id}/hidden` | Take a title off the shelves, or put it back |
//! | `POST /v1/history/{id}/progress` | Remember that an event was read |
//! | `GET /v1/assets/{id}` | A picture |
//! | `POST /v1/launches` | Start a title. Needs an `Idempotency-Key` header |
//! | `POST /v1/preferences` | Start this copy from now on, without asking |
//! | `GET /v1/launches/{id}` | What became of a launch |
//! | `GET /v1/store` | Games in GOG and Steam with their prices. Takes `stores`, `shelf`, `query`, `page` and `country` |
//! | `GET /v1/store/settings` | The country for the prices, and the stores that may be signed in |
//! | `POST /v1/store/visits` | Open a store's own pages, with a game for the cart |
//! | `DELETE /v1/store/kept/{store}` | Forget the sign-in and cart of a store |
//! | `GET /v1/devices` | Drives that are cartridges or could become one, and disc drives |
//! | `POST /v1/devices/look` | Look at all drives again |
//! | `POST /v1/devices/{id}/film` | Give a disc a title in the library, so that it can start |
//! | `GET /v1/devices/{id}/backup` | What saving a disc would mean |
//! | `POST /v1/backups` | Save a disc, once the owner agreed. Needs an `Idempotency-Key` header |
//! | `GET`, `POST`, `DELETE /v1/copies` | Put an installed GOG game on a drive, which becomes a cartridge. Or stop that |
//! | `GET /v1/jobs` | Discs that are being saved, and how the last ones ended |
//! | `POST /v1/jobs/{id}/cancel` | Stop one |
//! | `DELETE /v1/jobs/{id}` | Clear away one that ended, with what is left of it |
//! | `GET /v1/devices/{id}/games` | The games on a drive |
//! | `POST /v1/devices/{id}/eject` | Let go of a drive |
//! | `POST /v1/registrations` | Approve a game on a drive as a cartridge |
//! | `DELETE /v1/registrations/{id}` | Take that back |
//! | `GET /v1/tags` | Whether tags work now, and the titles that have some |
//! | `POST /v1/tags/news` | What the last tap led to, once |
//! | `PUT`, `DELETE /v1/tags/pairing` | Pair the next tag with a title, or don't |
//! | `POST /v1/tags/pairing` | Take the tag, although it starts another title |
//! | `DELETE /v1/works/{id}/tags` | Forget the tags of a title |
//! | `POST /v1/theme/start` | The theme for a TV app that starts now, or null for the built-in one |
//! | `POST /v1/theme/works` | That theme is on the screen |
//! | `GET`, `PUT /v1/appearance` | How the profile's theme is chosen |
//! | `GET /v1/packages` | Themes and histories in the inbox |
//! | `POST /v1/packages/activate` | Install one of them, once the owner agreed |
//! | `GET /v1/events?epoch=E&after=N` | Wait for changes |

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{DefaultBodyLimit, FromRequestParts, MatchedPath, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use broker::{Broker, Launcher};
use contracts::{
    API_VERSION, AccountsView, ActivatePackage, AddFolder, Appearance, AppearanceView,
    AskBluetooth, AskForGame, AskProtectedDiscs, AskRemoteAccess, AskSound, AskWifi, BackupPlan,
    Behind, BluetoothView, CapabilityReport, Changes, CheckedCollection, ChoicesView, Choose,
    ComputerView, CopiesView, CopyGame, DeviceState, DevicesView, Diagnostics, DiscFilm, DraftView,
    DriveGame, FolderView, FoldersView, Hello, HistoryPage, HomeResult, JobView, KeepKey,
    KeepTimeline, KeyName, KeyState, KeyView, LaunchRequest, LaunchState, Problem, ProtectedDiscs,
    RegisterCartridge, RemoteAccessView, RunOnComputer, ShareTimelines, SharedTimelines,
    ShownTheme, SoundView, StartBackup, StoreCountry, StoreName, StorePage, StoreSettings,
    StoreShelf, TagNews, TagTarget, TagsView, TimelinesView, VisitStore, WaitingPackage, WifiView,
    WorkPage, WorkView, WriteTimelines,
};
use domain::{Day, Id, Provider, WorkKind};
use installer::InstallError;
use library::{Cursor, Filter, Library, LibraryError, Origin, PAGE_LIMIT, Refusal};
use loopback::{Endpoint, Sessions};
use packaging::Kind;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify};

use crate::accounts::{AccountError, Accounts};
use crate::appearance::{ThemeError, Themes};
use crate::backups::{BackupError, Backups};
use crate::capabilities::{Now, report};
use crate::cartridges::{CartridgeError, Cartridges};
use crate::choices;
use crate::computer::Computer;
use crate::connections::Connections;
use crate::copies::{Copies, CopyError};
use crate::covers::Covers;
use crate::discs::{DiscError, Discs};
use crate::event_pictures::EventPictures;
use crate::gog_games::GogError;
use crate::home::{self, Home, HomeError};
use crate::keys::Keys;
use crate::log::Log;
use crate::makemkv::makemkv;
use crate::protected::Protected;
use crate::roots::{FolderError, add_folder, folders, read_roots, remove_folder};
use crate::shared::SharedError;
use crate::stores::{Look, Stores, VisitError, countries, country, usual_country};
use crate::tags::{TagError, Tags};
use crate::timelines::{TimelineError, Timelines};

const MAX_BODY: usize = 64 * 1024;
const MAX_KEY: usize = 100;
const PAGE: usize = 50;
/// Nobody goes on for longer with a controller.
const MOST_STORE_PAGES: u32 = 100;
const RECENT: usize = 20;
/// These wait for something else on purpose. The log says how long a launch took.
const WAITS: [&str; 14] = [
    "/v1/accounts",
    "/v1/accounts/{store}",
    "/v1/collection",
    "/v1/collection/timelines",
    "/v1/collection/timelines/{id}",
    "/v1/events",
    "/v1/folders",
    "/v1/home",
    "/v1/keys/{name}",
    "/v1/keys/{name}/check",
    "/v1/launches",
    "/v1/protected-discs/key",
    "/v1/store",
    "/v1/store/visits",
];
/// Shorter than common HTTP client timeouts.
const LONGEST_WAIT: Duration = Duration::from_secs(20);

pub struct Service<L> {
    pub library: Arc<Mutex<Library>>,
    pub broker: Arc<Broker<L>>,
    pub tags: Arc<Tags>,
    pub themes: Themes,
    pub home: Arc<Home>,
    pub cartridges: Arc<Cartridges>,
    pub copies: Arc<Copies>,
    pub discs: Arc<Discs>,
    pub protected: Arc<Protected>,
    pub backups: Arc<Backups>,
    pub covers: Arc<Covers>,
    pub keys: Arc<Keys>,
    pub timelines: Arc<Timelines>,
    /// Wakes the search for games and films.
    pub look_now: Arc<Notify>,
    pub event_pictures: Arc<EventPictures>,
    pub stores: Arc<Stores>,
    pub computer: Computer,
    pub accounts: Arc<Accounts>,
    pub endpoint: Endpoint,
    pub data: PathBuf,
    pub quit: Arc<Notify>,
    /// The TV app got the news that everything closes, or there is none.
    pub told: Arc<Notify>,
    pub log: Arc<Log>,
    pub sessions: Sessions<Id>,
}

type Shared<L> = State<Arc<Service<L>>>;
type Reply<T> = Result<Json<T>, Refused>;

pub fn router<L: Launcher + 'static>(service: Service<L>) -> Router {
    let service = Arc::new(service);
    Router::new()
        .route("/v1/session", post(start_session).delete(end_session))
        .route("/v1/home", post(go_home))
        .route("/v1/quit", post(quit))
        .route("/v1/bootstrap", get(bootstrap))
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/diagnostics", get(diagnostics))
        .route("/v1/choices", get(chosen).put(choose))
        .route("/v1/computer", get(computer).post(run_computer_task))
        .route(
            "/v1/protected-discs",
            get(protected_discs).post(ask_protected_discs),
        )
        .route("/v1/protected-discs/key", put(keep_makemkv_key))
        .route(
            "/v1/remote-access",
            get(remote_access).post(ask_remote_access),
        )
        .route("/v1/wifi", get(wifi).post(ask_wifi))
        .route("/v1/bluetooth", get(bluetooth).post(ask_bluetooth))
        .route("/v1/sound", get(sound).post(ask_sound))
        .route(
            "/v1/behind",
            get(behind).post(show_behind).delete(close_behind),
        )
        .route("/v1/keys", get(known_keys))
        .route("/v1/keys/{name}", put(keep_key))
        .route("/v1/keys/{name}/check", post(check_key))
        .route("/v1/folders", get(approved_folders).post(approve_folder))
        .route("/v1/folders/{name}", delete(forget_folder))
        .route(
            "/v1/timelines",
            get(timelines).post(write_timelines).delete(stop_timelines),
        )
        .route("/v1/timelines/{id}", get(draft).delete(forget_draft))
        .route("/v1/timelines/{id}/keep", post(keep_draft))
        .route("/v1/collection", post(check_shared))
        .route("/v1/collection/timelines", post(share_timelines))
        .route("/v1/collection/timelines/{id}", post(take_shared))
        .route("/v1/library", get(browse))
        .route("/v1/recent", get(recent))
        .route("/v1/works/{id}", get(work))
        .route("/v1/works/{id}/history", get(history))
        .route("/v1/works/{id}/facts", post(ask_again))
        .route("/v1/works/{id}/hidden", put(hide))
        .route("/v1/history/{id}/progress", post(progress))
        .route("/v1/assets/{id}", get(picture))
        .route("/v1/launches", post(launch))
        .route("/v1/preferences", post(prefer))
        .route("/v1/launches/{id}", get(launched))
        .route("/v1/store", get(store_page))
        .route("/v1/store/settings", get(store_settings))
        .route("/v1/store/visits", post(visit_store))
        .route("/v1/store/kept/{store}", delete(forget_store))
        .route("/v1/accounts", get(accounts).post(ask_for_game))
        .route("/v1/accounts/{store}", post(sign_in).delete(sign_out))
        .route("/v1/steam", post(open_steam))
        .route("/v1/devices", get(devices))
        .route("/v1/devices/look", post(look))
        .route("/v1/devices/{id}/film", post(add_film))
        .route("/v1/devices/{id}/backup", get(backup_plan))
        .route("/v1/backups", post(start_backup))
        .route(
            "/v1/copies",
            get(copies).post(start_copy).delete(clear_copy),
        )
        .route("/v1/jobs", get(jobs))
        .route("/v1/jobs/{id}", delete(clear_job))
        .route("/v1/jobs/{id}/cancel", post(cancel_job))
        .route("/v1/devices/{id}/games", get(drive_games))
        .route("/v1/devices/{id}/eject", post(eject))
        .route("/v1/registrations", post(register))
        .route("/v1/registrations/{id}", delete(unregister))
        .route("/v1/tags", get(tags))
        .route("/v1/tags/news", post(tag_news))
        .route("/v1/tags/trial", put(try_tags).delete(stop_trying))
        .route(
            "/v1/tags/pairing",
            put(start_pairing).post(replace_tag).delete(stop_pairing),
        )
        .route("/v1/works/{id}/tags", delete(forget_tags))
        .route("/v1/theme/start", post(start_theme))
        .route("/v1/theme/works", post(theme_works))
        .route("/v1/appearance", get(appearance).put(change_appearance))
        .route("/v1/packages", get(packages))
        .route("/v1/packages/activate", post(activate))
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
            active_revision: None,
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
            LibraryError::Changed(active) => {
                let message = "That game already has a history.";
                let mut refused = Self::new(StatusCode::CONFLICT, "REVISION_CONFLICT", message);
                refused.1.active_revision = active;
                refused
            }
            LibraryError::Package(packaging::PackageError::Refused { .. })
            | LibraryError::Invalid(_)
            | LibraryError::NoSuchGame(_)
            | LibraryError::HasAnother(..)
            | LibraryError::AnotherGame(_) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "BAD_PACKAGE",
                error.to_string(),
            ),
            // The text can hold a path or a title, so it stays in this program's own output.
            error => {
                eprintln!("media-core: {error}");
                let message = "The library could not be used.";
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "LIBRARY", message)
            }
        }
    }
}

impl From<CartridgeError> for Refused {
    fn from(error: CartridgeError) -> Self {
        let message = error.to_string();
        match error {
            CartridgeError::Library(error) => error.into(),
            CartridgeError::Gone => Self::new(StatusCode::CONFLICT, "DEVICE_CHANGED", message),
            CartridgeError::InUse => Self::new(StatusCode::CONFLICT, "BUSY", message),
            CartridgeError::CannotPlay | CartridgeError::Drive(_) => {
                Self::new(StatusCode::UNPROCESSABLE_ENTITY, "DEVICE", message)
            }
        }
    }
}

impl From<CopyError> for Refused {
    fn from(error: CopyError) -> Self {
        let message = error.to_string();
        match error {
            CopyError::Cartridge(error) => error.into(),
            CopyError::Busy => Self::new(StatusCode::CONFLICT, "BUSY", message),
            CopyError::NoGame => Self::new(StatusCode::CONFLICT, "NOT_THERE", message),
        }
    }
}

impl From<DiscError> for Refused {
    fn from(error: DiscError) -> Self {
        let message = error.to_string();
        match error {
            DiscError::Library(error) => error.into(),
            DiscError::Gone => Self::new(StatusCode::CONFLICT, "DEVICE_CHANGED", message),
            DiscError::InUse => Self::new(StatusCode::CONFLICT, "BUSY", message),
            DiscError::Drive(_) => Self::new(StatusCode::UNPROCESSABLE_ENTITY, "DEVICE", message),
        }
    }
}

impl From<BackupError> for Refused {
    fn from(error: BackupError) -> Self {
        let message = error.to_string();
        let conflict = |code| Self::new(StatusCode::CONFLICT, code, message);
        match error {
            BackupError::Library(error) => error.into(),
            BackupError::Disc(error) => error.into(),
            BackupError::NoTool | BackupError::NoDestination => conflict("NOT_SET_UP"),
            BackupError::InUse => conflict("BUSY"),
            BackupError::TooLate => conflict("TOO_LATE"),
        }
    }
}

impl From<GogError> for Refused {
    fn from(error: GogError) -> Self {
        let code = match error {
            GogError::NoProgram => "NOT_SET_UP",
            GogError::NoSignIn => "NO_SIGN_IN",
            GogError::Http(_) => "NO_ANSWER",
            GogError::Io(error) => return LibraryError::Io(error).into(),
        };
        Self::new(StatusCode::CONFLICT, code, error.to_string())
    }
}

impl From<AccountError> for Refused {
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Gog(error) => error.into(),
            AccountError::Steam(error) => {
                Self::new(StatusCode::CONFLICT, error.code(), error.to_string())
            }
            AccountError::Visit(error) => error.into(),
            AccountError::Library(error) => error.into(),
        }
    }
}

impl From<VisitError> for Refused {
    fn from(error: VisitError) -> Self {
        let code = match error {
            VisitError::Busy => "BUSY",
            VisitError::NoProgram => "NOT_SET_UP",
            VisitError::DidNotOpen | VisitError::Io(_) => "DID_NOT_OPEN",
        };
        Self::new(StatusCode::CONFLICT, code, error.to_string())
    }
}

impl From<TimelineError> for Refused {
    fn from(error: TimelineError) -> Self {
        let message = error.to_string();
        match error {
            TimelineError::Library(error) | TimelineError::Shared(SharedError::Library(error)) => {
                error.into()
            }
            TimelineError::Shared(SharedError::NoKey) => {
                Self::new(StatusCode::CONFLICT, "NOT_SET_UP", message)
            }
            TimelineError::Shared(_) => Self::new(StatusCode::BAD_GATEWAY, "COLLECTION", message),
            TimelineError::NoKey => Self::new(StatusCode::CONFLICT, "NOT_SET_UP", message),
            TimelineError::Busy => Self::new(StatusCode::CONFLICT, "BUSY", message),
        }
    }
}

impl From<FolderError> for Refused {
    fn from(error: FolderError) -> Self {
        let message = error.to_string();
        let refused = |code| Self::new(StatusCode::CONFLICT, code, message);
        match error {
            FolderError::Gone => refused("NOT_THERE"),
            FolderError::Listed => refused("LISTED"),
            FolderError::Nothing => refused("NOTHING_FOUND"),
            FolderError::Damaged => refused("NOT_SET_UP"),
            FolderError::Io(error) => LibraryError::Io(error).into(),
        }
    }
}

impl From<TagError> for Refused {
    fn from(error: TagError) -> Self {
        let message = error.to_string();
        match error {
            TagError::Library(error) => error.into(),
            TagError::NotConnected => Self::new(StatusCode::CONFLICT, "NOT_SET_UP", message),
            TagError::TooLate => Self::new(StatusCode::CONFLICT, "TOO_LATE", message),
        }
    }
}

impl From<ThemeError> for Refused {
    fn from(error: ThemeError) -> Self {
        match error {
            ThemeError::Library(error) => error.into(),
            ThemeError::NotInstalled | ThemeError::NotNamed => Self::invalid(error.to_string()),
            ThemeError::Install(InstallError::Io(_) | InstallError::Damaged(_)) => {
                eprintln!("media-core: {error}");
                let message = "The installed themes could not be used.";
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "THEMES", message)
            }
            ThemeError::Install(error) => Self::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "BAD_PACKAGE",
                error.to_string(),
            ),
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
    let route = request.extensions().get::<MatchedPath>().cloned();
    let route = route.as_ref().map_or("nothing", MatchedPath::as_str);
    if WAITS.contains(&route) {
        return next.run(request).await;
    }
    let answered = service.log.asked();
    let response = next.run(request).await;
    answered(route, response.status().as_u16());
    response
}

async fn diagnostics<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Json<Diagnostics> {
    Json(service.log.view())
}

async fn chosen<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> Reply<ChoicesView> {
    let view = tokio::task::spawn_blocking(move || choices::view(&service.data)).await;
    let view = view.map_err(std::io::Error::other).flatten();
    Ok(Json(view.map_err(LibraryError::Io)?))
}

async fn computer<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<ComputerView> {
    let view = tokio::task::spawn_blocking(move || service.computer.view(&service.data)).await;
    let view = view.map_err(std::io::Error::other).flatten();
    let view = view.map_err(LibraryError::Io)?;
    view.map(Json).ok_or_else(Refused::not_found)
}

async fn run_computer_task<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<RunOnComputer>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(RunOnComputer { task }) = body?;
    let log = service.log.clone();
    let done = tokio::task::spawn_blocking(move || service.computer.run_task(task)).await;
    match done.map_err(std::io::Error::other).flatten() {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(Refused::not_found()),
        Err(error) => {
            log.problem("the computer", &error);
            let message = "This computer did not do that. Try again.";
            Err(Refused::new(StatusCode::CONFLICT, "REFUSED", message))
        }
    }
}

async fn protected_discs<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<ProtectedDiscs> {
    if !service.computer.is_ours() {
        return Err(Refused::not_found());
    }
    Ok(Json(service.protected.view()))
}

/// Turning it on takes a while, and the answer doesn't wait for it.
async fn ask_protected_discs<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AskProtectedDiscs>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(AskProtectedDiscs { kind, on }) = body?;
    if !service.computer.is_ours() {
        return Err(Refused::not_found());
    }
    let protected = service.protected.clone();
    if on {
        tokio::task::spawn_blocking(move || protected.get(kind));
        return Ok(StatusCode::ACCEPTED);
    }
    let done = tokio::task::spawn_blocking(move || protected.forget(kind)).await;
    done.map_err(std::io::Error::other)
        .flatten()
        .map_err(|error| {
            service.log.problem("what opens protected discs", &error);
            let message = "That could not be turned off now. Try again in a while.";
            Refused::new(StatusCode::CONFLICT, "REFUSED", message)
        })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn keep_makemkv_key<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<KeepKey>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    // The text of this error can quote the key.
    let Json(KeepKey { key }) = body.map_err(|_| Refused::invalid("That is not a key."))?;
    let is_plain = |letter: char| letter.is_ascii_graphic();
    if key.is_empty() || key.starts_with('-') || !key.chars().all(is_plain) {
        return Err(Refused::invalid("That is not a key."));
    }
    let tool = makemkv(&service.data).map_err(LibraryError::Io)?;
    let tool = tool.ok_or_else(Refused::not_found)?;
    if tool.register(&key).await.map_err(LibraryError::Io)? {
        return Ok(StatusCode::NO_CONTENT);
    }
    let message = "MakeMKV refuses this key. Look for a missing letter.";
    Err(Refused::new(StatusCode::CONFLICT, "REFUSED", message))
}

async fn remote_access<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<RemoteAccessView> {
    let view = tokio::task::spawn_blocking(move || service.computer.remote_access()).await;
    let view = view.map_err(std::io::Error::other).flatten();
    let view = view.map_err(LibraryError::Io)?;
    view.map(Json).ok_or_else(Refused::not_found)
}

async fn ask_remote_access<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AskRemoteAccess>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let log = service.log.clone();
    let done = tokio::task::spawn_blocking(move || service.computer.ask_remote_access(&wanted));
    let message = match done.await.map_err(std::io::Error::other).flatten() {
        Ok(()) => return Ok(StatusCode::NO_CONTENT),
        Err(error) => match error.kind() {
            std::io::ErrorKind::NotFound => return Err(Refused::not_found()),
            std::io::ErrorKind::InvalidInput => "GitHub has no account with such a name.",
            _ => {
                log.problem("remote access", &error);
                "That did not work. Check the name, and that the account has an SSH key on GitHub."
            }
        },
    };
    Err(Refused::new(StatusCode::CONFLICT, "REFUSED", message))
}

/// Does something with the connections of our own system. A person reads `what` if it doesn't work.
async fn with_connections<L: Launcher + 'static, T: Send + 'static>(
    service: Arc<Service<L>>,
    what: &'static str,
    act: impl FnOnce(&Connections) -> std::io::Result<T> + Send + 'static,
) -> Result<T, Refused> {
    if !service.computer.is_ours() {
        return Err(Refused::not_found());
    }
    let log = service.log.clone();
    let done = tokio::task::spawn_blocking(move || act(&service.computer.connections)).await;
    let done = done.map_err(std::io::Error::other).flatten();
    done.map_err(|error| {
        log.problem("a connection of the computer", &error);
        Refused::new(StatusCode::CONFLICT, "REFUSED", what)
    })
}

async fn wifi<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> Reply<WifiView> {
    let what = "The networks can't be read now.";
    let view = with_connections(service, what, Connections::wifi).await?;
    Ok(Json(view))
}

async fn ask_wifi<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AskWifi>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let what = match wanted {
        AskWifi::Connect { .. } => "That network did not let this computer in. Check the password.",
        AskWifi::Forget { .. } => "That network could not be forgotten.",
    };
    with_connections(service, what, move |all| all.ask_wifi(&wanted)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn bluetooth<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<BluetoothView> {
    let what = "Bluetooth can't be read now.";
    let view = with_connections(service, what, Connections::bluetooth).await?;
    Ok(Json(view))
}

async fn ask_bluetooth<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AskBluetooth>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let what = match wanted {
        AskBluetooth::Connect { .. } => {
            "It did not connect. Hold its pairing button until its light blinks fast, and try again."
        }
        AskBluetooth::Forget { .. } => "It could not be forgotten.",
    };
    with_connections(service, what, move |all| all.ask_bluetooth(&wanted)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sound<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> Reply<SoundView> {
    let what = "The sound can't be read now.";
    let view = with_connections(service, what, Connections::sound).await?;
    Ok(Json(view))
}

async fn ask_sound<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AskSound>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let what = "The sound did not change.";
    with_connections(service, what, move |all| all.ask_sound(&wanted)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Does something with the windows of our own system. `None` means that there is no other window.
async fn with_windows<L: Launcher + 'static, T: Send + 'static>(
    service: &Service<L>,
    act: impl FnOnce(&str) -> std::io::Result<Option<T>> + Send + 'static,
) -> Result<T, Refused> {
    if !service.computer.is_ours() {
        return Err(Refused::not_found());
    }
    let done = tokio::task::spawn_blocking(move || act(home::TITLE)).await;
    let done = done.map_err(std::io::Error::other).flatten();
    done.map_err(LibraryError::Io)?
        .ok_or_else(Refused::not_found)
}

async fn behind<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> Reply<Behind> {
    let title = with_windows(&service, desktop::behind).await?;
    Ok(Json(Behind { title }))
}

async fn show_behind<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Result<StatusCode, Refused> {
    let act = |ours: &str| desktop::show_behind(ours).map(|done| done.then_some(()));
    with_windows(&service, act).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn close_behind<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Result<StatusCode, Refused> {
    let act = |ours: &str| desktop::close_behind(ours).map(|done| done.then_some(()));
    with_windows(&service, act).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn choose<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<Choose>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let asks_others = wanted.store_facts.is_some() || wanted.scraper.is_some();
    let wants_pictures = wanted.timeline_pictures == Some(true);
    let (look_now, event_pictures) = (service.look_now.clone(), service.event_pictures.clone());
    let done = tokio::task::spawn_blocking(move || choices::choose(&service.data, &wanted)).await;
    match done.map_err(std::io::Error::other).flatten() {
        Ok(()) => {
            if asks_others {
                look_now.notify_one();
            }
            if wants_pictures {
                event_pictures.look_soon();
            }
            Ok(StatusCode::NO_CONTENT)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let message = "That is not on this computer.";
            Err(Refused::new(StatusCode::CONFLICT, "NOT_THERE", message))
        }
        Err(error) => Err(LibraryError::Io(error).into()),
    }
}

/// Checks that the caller may read the endpoint file, and speaks the same version.
/// The owner can also edit this file, and only they can mend it.
fn unreadable_keys(error: std::io::Error) -> Refused {
    if error.kind() == std::io::ErrorKind::InvalidData {
        let message = format!("{error}: this can't be read. Look for a missing comma or quote.");
        return Refused::new(StatusCode::CONFLICT, "NOT_SET_UP", message);
    }
    LibraryError::Io(error).into()
}

async fn known_keys<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<Vec<KeyView>> {
    Ok(Json(service.keys.view().map_err(unreadable_keys)?))
}

async fn keep_key<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(name): Path<KeyName>,
    body: Result<Json<KeepKey>, JsonRejection>,
) -> Reply<KeyView> {
    // The text of this error can quote the key.
    let Json(KeepKey { key }) = body.map_err(|_| Refused::invalid("That is not a key."))?;
    service.keys.keep(name, &key).map_err(unreadable_keys)?;
    ask_about_key(&service, name).await
}

async fn check_key<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(name): Path<KeyName>,
) -> Reply<KeyView> {
    ask_about_key(&service, name).await
}

async fn ask_about_key<L>(service: &Service<L>, name: KeyName) -> Reply<KeyView> {
    let state = service.keys.check(name).await.map_err(unreadable_keys)?;
    let looks = matches!(name, KeyName::Tmdb | KeyName::Igdb | KeyName::TheGamesDb);
    if looks && state == KeyState::Works {
        service.look_now.notify_one();
    }
    Ok(Json(KeyView { name, state }))
}

/// A sleeping drive can take seconds.
async fn beside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, FolderError> + Send + 'static,
) -> Result<T, Refused> {
    let done = tokio::task::spawn_blocking(work).await;
    Ok(done.map_err(|error| LibraryError::Io(std::io::Error::other(error)))??)
}

async fn approved_folders<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<FoldersView> {
    Ok(Json(beside(move || folders(&service.data)).await?))
}

async fn approve_folder<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AddFolder>, JsonRejection>,
) -> Reply<FolderView> {
    let Json(wanted) = body?;
    let data = service.data.clone();
    let added = beside(move || add_folder(&data, &wanted)).await?;
    service.look_now.notify_one();
    Ok(Json(added))
}

async fn forget_folder<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(name): Path<String>,
) -> Result<StatusCode, Refused> {
    let (data, wanted) = (service.data.clone(), name.clone());
    if !beside(move || remove_folder(&data, &wanted)).await? {
        return Err(Refused::not_found());
    }
    service.library.lock().await.root_gone(&name).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn admit(endpoint: &Endpoint, hello: &Hello) -> Result<(), Refused> {
    if !endpoint.accepts(&hello.secret) {
        return Err(no_session());
    }
    if hello.version != API_VERSION {
        let message = "The TV app and the service come from different versions.";
        return Err(Refused::new(StatusCode::CONFLICT, "VERSION", message));
    }
    Ok(())
}

async fn start_session<L: Launcher + 'static>(
    State(service): Shared<L>,
    body: Result<Json<Hello>, JsonRejection>,
) -> Reply<Value> {
    let Json(hello) = body?;
    admit(&service.endpoint, &hello)?;
    let profile = service.library.lock().await.first_profile().await?;
    let token = service.sessions.start(profile).map_err(LibraryError::Io)?;
    Ok(Json(json!({ "token": token })))
}

async fn go_home<L: Launcher + 'static>(
    State(service): Shared<L>,
    body: Result<Json<Hello>, JsonRejection>,
) -> Reply<HomeResult> {
    let Json(hello) = body?;
    admit(&service.endpoint, &hello)?;
    let result = service.home.bring_up(&service.library).await;
    result.map(Json).map_err(|error| match error {
        HomeError::Library(error) => error.into(),
        error => Refused::new(StatusCode::CONFLICT, "NOT_SET_UP", error.to_string()),
    })
}

async fn quit<L: Launcher + 'static>(
    State(service): Shared<L>,
    body: Result<Json<Hello>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(hello) = body?;
    // An installer has to close an older or newer version too.
    if !service.endpoint.accepts(&hello.secret) {
        return Err(no_session());
    }
    let jobs = service.backups.jobs().await?;
    if jobs.iter().any(|job| job.state.is_active()) {
        let message = "A disc is being saved. Wait for it, or stop it in the TV app.";
        return Err(Refused::new(StatusCode::CONFLICT, "BUSY", message));
    }
    service.library.lock().await.ask_to_close().await?;
    if service.sessions.is_empty() {
        service.told.notify_one();
    }
    service.quit.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn capabilities<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<CapabilityReport> {
    let button = service.home.has_button();
    // A sleeping drive can take seconds.
    let drives = service.discs.view(&service.library).await?;
    let now = Now {
        button,
        drive: !drives.is_empty(),
        reader: service.tags.is_connected(),
        covers: service.covers.status(),
        store_window: service.stores.visits.is_set_up(),
        gogdl: service.accounts.gog.is_set_up(),
        is_ours: service.computer.is_ours(),
    };
    let report = tokio::task::spawn_blocking(move || report(&service.data, now)).await;
    Ok(Json(report.map_err(|error| {
        LibraryError::Io(std::io::Error::other(error))
    })?))
}

async fn end_session<L: Launcher + 'static>(
    State(service): Shared<L>,
    headers: HeaderMap,
) -> Result<StatusCode, Refused> {
    let profile = service.sessions.caller(&headers);
    if service.sessions.end(&headers) {
        if let Some(profile) = profile {
            service.themes.closed(&profile);
        }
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
    hidden: bool,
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
        hidden: asked.hidden,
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
    if !(1..=PAGE_LIMIT).contains(&limit) {
        let limits = format!("The limit is 1 to {PAGE_LIMIT}.");
        return Err(Refused::invalid(limits));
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

async fn timelines<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<TimelinesView> {
    Ok(Json(service.timelines.view().await?))
}

async fn write_timelines<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    body: Result<Json<WriteTimelines>, JsonRejection>,
) -> Reply<TimelinesView> {
    let Json(asked) = body?;
    let work = asked.work_id.as_ref();
    service.timelines.ask(work, &profile).await?;
    Ok(Json(service.timelines.view().await?))
}

async fn stop_timelines<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> StatusCode {
    service.timelines.stop().await;
    StatusCode::NO_CONTENT
}

async fn check_shared<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<CheckedCollection> {
    Ok(Json(service.timelines.check(true).await?))
}

async fn share_timelines<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<ShareTimelines>, JsonRejection>,
) -> Reply<SharedTimelines> {
    let Json(asked) = body?;
    let work = asked.work_id.as_ref();
    Ok(Json(service.timelines.share(work).await?))
}

async fn take_shared<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(work): Path<String>,
    body: Result<Json<KeepTimeline>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(asked) = body?;
    let expected = asked.expected_revision;
    service.timelines.take(&id(work)?, expected).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn draft<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(work): Path<String>,
) -> Reply<DraftView> {
    Ok(Json(service.timelines.draft(&id(work)?, &profile).await?))
}

async fn keep_draft<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(work): Path<String>,
    body: Result<Json<KeepTimeline>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(asked) = body?;
    let expected = asked.expected_revision;
    let timelines = &service.timelines;
    timelines.keep(&id(work)?, &profile, expected).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn forget_draft<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(work): Path<String>,
) -> Result<StatusCode, Refused> {
    service.timelines.forget(&id(work)?).await?;
    Ok(StatusCode::NO_CONTENT)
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
    let asset = id(asset)?;
    if Stores::is_picture(&asset) {
        let picture = service.stores.picture(&asset).await;
        let (kind, bytes) = picture.ok_or_else(Refused::not_found)?;
        return Ok(([(header::CONTENT_TYPE, kind)], bytes).into_response());
    }
    let picture = service.library.lock().await.picture(&asset).await?;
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

/// Names one press of a button, however often the request for it is sent.
fn key(headers: &HeaderMap) -> Result<String, Refused> {
    headers
        .get("Idempotency-Key")
        .and_then(|key| key.to_str().ok())
        .filter(|key| (1..=MAX_KEY).contains(&key.len()))
        .map(str::to_owned)
        .ok_or_else(|| Refused::invalid("The Idempotency-Key header needs 1 to 100 characters."))
}

async fn launch<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    headers: HeaderMap,
    body: Result<Json<LaunchRequest>, JsonRejection>,
) -> Result<Response, Refused> {
    let Json(request) = body?;
    let key = key(&headers)?;
    // The TV app is the only client. Tags and cartridges reach the broker from inside.
    let origin = match request.return_to {
        Some(ref anchor) if anchor.event_id.is_some() => Origin::History,
        _ => Origin::Remote,
    };
    // Finishes even if the client goes away. It learns the result by asking again.
    let broker = service.clone();
    let work = async move {
        let begin = std::time::Instant::now();
        let answer = broker.broker.launch(&profile, &key, origin, &request).await;
        if let Ok(Ok(receipt)) = &answer {
            broker.log.launched(origin, receipt, begin.elapsed());
        }
        answer
    };
    let answer = tokio::spawn(work).await.map_err(|_| {
        let message = "The service failed. Ask again with the same key.";
        Refused::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", message)
    })??;
    let conflict = |code, message: &str| Refused::new(StatusCode::CONFLICT, code, message);
    Err(match answer {
        Ok(receipt) => {
            if receipt.state == LaunchState::Failed {
                service.cartridges.check_soon();
            }
            return Ok((StatusCode::ACCEPTED, Json(receipt)).into_response());
        }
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hide {
    hidden: bool,
}

/// Asks the stores and collections again about one title.
async fn ask_again<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(work): Path<String>,
) -> Result<StatusCode, Refused> {
    service.library.lock().await.ask_again(&id(work)?).await?;
    service.look_now.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

async fn hide<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(work): Path<String>,
    body: Result<Json<Hide>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(Hide { hidden }) = body?;
    service
        .library
        .lock()
        .await
        .hide(&id(work)?, hidden)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Prefer {
    source_id: Id,
}

async fn prefer<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    body: Result<Json<Prefer>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(Prefer { source_id }) = body?;
    let mut library = service.library.lock().await;
    library.prefer(&profile, &source_id).await?;
    Ok(StatusCode::NO_CONTENT)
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AskStore {
    /// Names separated by commas.
    stores: String,
    shelf: StoreShelf,
    #[serde(default)]
    query: String,
    page: Option<u32>,
    /// Counts until the owner chose one in Settings.
    country: Option<String>,
}

async fn store_page<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    query: Result<Query<AskStore>, QueryRejection>,
) -> Reply<StorePage> {
    let Query(asked) = query?;
    let names = asked.stores.split(',');
    let mut stores = names
        .map(|name| serde_json::from_value::<StoreName>(name.into()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Refused::invalid(error.to_string()))?;
    stores.sort();
    stores.dedup();
    let page = asked.page.unwrap_or(1);
    let query = asked.query.trim().to_owned();
    if !(1..=MOST_STORE_PAGES).contains(&page) || query.chars().count() > MAX_KEY {
        return Err(Refused::invalid("That is too much to ask."));
    }
    if (asked.shelf == StoreShelf::Search) == query.is_empty() {
        return Err(Refused::invalid(
            "Only a search has words, and it needs some.",
        ));
    }
    let chosen = choices::store_country(&service.data).map_err(LibraryError::Io)?;
    let from_client = asked.country.as_deref().and_then(country);
    let look = Look {
        stores,
        shelf: asked.shelf,
        query,
        page,
        country: chosen.or(from_client).unwrap_or_else(usual_country),
    };
    let mut page = service.stores.page(&look).await;
    let mut library = service.library.lock().await;
    for game in &mut page.games {
        for offer in &mut game.offers {
            let provider = match offer.store {
                StoreName::Gog => Provider::Gog,
                StoreName::Steam => Provider::Steam,
            };
            let copy = library.copy_of(provider, &offer.id).await?;
            offer.owned = copy.map(|(work, _)| work);
        }
        // Nobody has to compare prices for a game that they have.
        if game.offers.iter().any(|offer| offer.owned.is_some()) {
            game.lowest = None;
        }
    }
    Ok(Json(page))
}

async fn store_settings<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<StoreSettings> {
    let chosen = choices::store_country(&service.data).map_err(LibraryError::Io)?;
    let countries = countries().iter().map(|country| StoreCountry {
        code: country.code.into(),
        name: country.name.into(),
    });
    let stores = [StoreName::Gog, StoreName::Steam].into_iter();
    let is_kept = |store: &StoreName| service.stores.visits.is_kept(*store);
    Ok(Json(StoreSettings {
        country: chosen.map(|country| country.code.into()),
        countries: countries.collect(),
        kept: stores.filter(is_kept).collect(),
    }))
}

async fn visit_store<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<VisitStore>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let window = service.stores.visit(wanted.store, wanted.id.as_deref());
    let mut window = window.await.ok_or_else(Refused::not_found)??;
    tokio::spawn(async move {
        let _ = window.wait().await;
        service.stores.visits.closed();
        // Somebody may have bought something.
        service.accounts.ask_now.notify_one();
        if let Err(error) = service.home.bring_up(&service.library).await {
            service.log.problem("the way back from a store", &error);
        }
    });
    Ok(StatusCode::ACCEPTED)
}

async fn forget_store<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(store): Path<StoreName>,
) -> Result<StatusCode, Refused> {
    service.accounts.sign_out(store).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct WhichGames {
    /// Only the ones that something happens to.
    #[serde(default)]
    busy: bool,
}

async fn accounts<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Query(which): Query<WhichGames>,
) -> Reply<AccountsView> {
    Ok(Json(service.accounts.view(which.busy).await?))
}

async fn ask_for_game<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<AskForGame>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(asked) = body?;
    let done = service.accounts.ask(asked.store, asked.id, asked.task);
    match done.await? {
        true => Ok(StatusCode::ACCEPTED),
        false => Err(Refused::not_found()),
    }
}

async fn sign_in<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(store): Path<StoreName>,
) -> Result<StatusCode, Refused> {
    let window = service.accounts.sign_in(store).await?;
    tokio::spawn(async move {
        let output = window.wait_with_output().await;
        service.stores.visits.closed();
        let said = output.map(|output| output.stdout).unwrap_or_default();
        let said = String::from_utf8_lossy(&said);
        if let Err(error) = service.accounts.signed_in(store, &said).await {
            service.log.problem("the sign-in to a store", &error);
        }
        if let Err(error) = service.home.bring_up(&service.library).await {
            service.log.problem("the way back from a store", &error);
        }
    });
    Ok(StatusCode::ACCEPTED)
}

async fn sign_out<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(store): Path<StoreName>,
) -> Result<StatusCode, Refused> {
    service.accounts.sign_out(store).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn open_steam(_: Caller) -> Result<StatusCode, Refused> {
    let done = tokio::task::spawn_blocking(desktop::open_steam).await;
    match done.map_err(std::io::Error::other).flatten() {
        Ok(()) => Ok(StatusCode::ACCEPTED),
        Err(_) => Err(Refused::new(
            StatusCode::CONFLICT,
            "NO_STEAM",
            "Steam could not be opened.",
        )),
    }
}

async fn devices<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
) -> Reply<DevicesView> {
    let roots = read_roots(&service.data).unwrap_or_default();
    let known: Vec<PathBuf> = roots.into_iter().map(|root| root.path).collect();
    let drives = service
        .cartridges
        .drives(&service.library, &profile, &known);
    let drives = drives.await?;
    let disc_drives = service.discs.view(&service.library).await?;
    let any = |state| drives.iter().any(|drive| drive.state == state);
    let cartridge = [DeviceState::Ready, DeviceState::NeedsReview];
    Ok(Json(DevicesView {
        disc: if disc_drives.iter().any(|drive| drive.film.is_some()) {
            DeviceState::Ready
        } else {
            DeviceState::Empty
        },
        cartridge: cartridge
            .into_iter()
            .find(|state| any(*state))
            .unwrap_or(DeviceState::Empty),
        drives,
        disc_drives,
    }))
}

async fn drive_games<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(drive): Path<String>,
) -> Reply<Vec<DriveGame>> {
    let drive = id(drive)?;
    let games = service.cartridges.games(&service.library, &drive);
    Ok(Json(games.await?))
}

async fn eject<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(drive): Path<String>,
) -> Result<StatusCode, Refused> {
    let drive = id(drive)?;
    if drive.as_str().starts_with("disc-") {
        keep_in(&service, &drive).await?;
        service.discs.eject(&service.library, &drive).await?;
    } else {
        let ejected = service.cartridges.eject(&service.library, &drive);
        ejected.await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn tags<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
) -> Reply<TagsView> {
    let view = service.tags.view(&service.library, &profile);
    Ok(Json(view.await?))
}

async fn tag_news<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Json<Option<TagNews>> {
    Json(service.tags.take_news().await)
}

async fn start_pairing<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<TagTarget>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(target) = body?;
    service.tags.start_pairing(&service.library, target).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn replace_tag<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
) -> Result<StatusCode, Refused> {
    service.tags.replace(&service.library, &profile).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stop_pairing<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> StatusCode {
    service.tags.stop_pairing().await;
    StatusCode::NO_CONTENT
}

async fn try_tags<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> StatusCode {
    service.tags.try_out(true).await;
    StatusCode::NO_CONTENT
}

async fn stop_trying<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> StatusCode {
    service.tags.try_out(false).await;
    StatusCode::NO_CONTENT
}

async fn forget_tags<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    Path(work): Path<String>,
) -> Result<StatusCode, Refused> {
    let mut library = service.library.lock().await;
    library.forget_tags(&profile, &id(work)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Finds a disc drive that was just plugged in, and checks every cartridge again.
async fn look<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Result<StatusCode, Refused> {
    service.discs.look(&service.library, true).await?;
    service.cartridges.look(&service.library, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Refuses while the disc in a drive is being saved.
async fn keep_in<L>(service: &Service<L>, disc: &Id) -> Result<(), Refused> {
    let drive = service.discs.check(disc).await;
    if let Ok(film) = drive
        && service.backups.is_using(&film.device).await?
    {
        return Err(BackupError::InUse.into());
    }
    Ok(())
}

async fn backup_plan<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(disc): Path<String>,
) -> Reply<BackupPlan> {
    Ok(Json(service.backups.plan(&id(disc)?).await?))
}

async fn start_backup<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    headers: HeaderMap,
    body: Result<Json<StartBackup>, JsonRejection>,
) -> Result<Response, Refused> {
    let Json(asked) = body?;
    let key = key(&headers)?;
    let job = service.backups.start(&profile, &key, &asked).await?;
    Ok((StatusCode::ACCEPTED, Json(job)).into_response())
}

async fn jobs<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> Reply<Vec<JobView>> {
    Ok(Json(service.backups.jobs().await?))
}

async fn cancel_job<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(job): Path<String>,
) -> Result<StatusCode, Refused> {
    service.backups.cancel(&id(job)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_job<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(job): Path<String>,
) -> Result<StatusCode, Refused> {
    service.backups.clear(&id(job)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_film<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(disc): Path<String>,
) -> Reply<DiscFilm> {
    let disc = id(disc)?;
    keep_in(&service, &disc).await?;
    let film = service.discs.add(&service.library, &disc).await?;
    Ok(Json(film))
}

/// Only the TV app's own sheet asks for this, after the owner agreed.
async fn register<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<RegisterCartridge>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(asked) = body?;
    let done = service.cartridges.register(&service.library, &asked);
    done.await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn copies<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> Reply<CopiesView> {
    Ok(Json(service.copies.view().await?))
}

async fn start_copy<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<CopyGame>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(asked) = body?;
    service.copies.start(asked).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn clear_copy<L: Launcher + 'static>(State(service): Shared<L>, _: Caller) -> StatusCode {
    service.copies.clear();
    StatusCode::NO_CONTENT
}

async fn unregister<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    Path(cartridge): Path<String>,
) -> Result<StatusCode, Refused> {
    let cartridge = id(cartridge)?;
    let mut library = service.library.lock().await;
    library.revoke_cartridge(&cartridge).await?;
    drop(library);
    service.cartridges.look(&service.library, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Today {
    year: i32,
    month: u32,
    day: u32,
}

async fn start_theme<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    body: Result<Json<Today>, JsonRejection>,
) -> Reply<Option<ShownTheme>> {
    let Json(Today { year, month, day }) = body?;
    let today = Day::new(year, month, day).ok_or_else(|| Refused::invalid("No such day."))?;
    let mut library = service.library.lock().await;
    Ok(Json(
        service.themes.start(&mut library, &profile, today).await?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Works {
    id: Id,
}

async fn theme_works<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
    body: Result<Json<Works>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    service.themes.works(&body?.0.id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn appearance<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
) -> Reply<AppearanceView> {
    let mut library = service.library.lock().await;
    Ok(Json(service.themes.view(&mut library, &profile).await?))
}

async fn change_appearance<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    body: Result<Json<Appearance>, JsonRejection>,
) -> Result<StatusCode, Refused> {
    let Json(wanted) = body?;
    let mut library = service.library.lock().await;
    service
        .themes
        .change(&mut library, &profile, wanted)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn packages<L: Launcher + 'static>(
    State(service): Shared<L>,
    _: Caller,
) -> Reply<Vec<WaitingPackage>> {
    let work = tokio::task::spawn_blocking(move || service.themes.waiting());
    let waiting = work.await.map_err(std::io::Error::other).flatten();
    Ok(Json(waiting.map_err(LibraryError::Io)?))
}

async fn activate<L: Launcher + 'static>(
    State(service): Shared<L>,
    Caller(profile): Caller,
    body: Result<Json<ActivatePackage>, JsonRejection>,
) -> Reply<Value> {
    let Json(asked) = body?;
    let found = service.themes.waiting_package(&asked.digest);
    let (kind, package) = found
        .map_err(LibraryError::Io)?
        .ok_or_else(Refused::not_found)?;
    if kind == Kind::History {
        let mut library = service.library.lock().await;
        let (id, revision) = library.publish(&package, asked.expected_revision).await?;
        return Ok(Json(json!({ "historyId": id, "revision": revision })));
    }
    let id = service.themes.install(&package)?;
    let mut library = service.library.lock().await;
    let selected = service.themes.select(&mut library, &profile, id.clone());
    selected.await?;
    Ok(Json(json!({ "themeId": id })))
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
        if !matches!(changes, Changes::ResyncRequired) {
            service.home.heard(after);
        }
        let nothing = matches!(&changes, Changes::Events { events, .. } if events.is_empty());
        if !nothing {
            if let Changes::Events { events, .. } = &changes
                && events.iter().any(|event| event.topic == "app.closing")
            {
                service.told.notify_one();
            }
            return Ok(Json(changes));
        }
        // An error means that the library is gone, and so is this service.
        match tokio::time::timeout_at(deadline, changed.changed()).await {
            Ok(Ok(())) => {}
            _ => return Ok(Json(changes)),
        }
    }
}
