//! The service behind the TV app. One runs for each signed-in user, and it is the only program that
//! opens the library.

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use accounts::Accounts;
use backups::Backups;
use broker::{Broker, Launcher};
use cartridges::Cartridges;
use copies::Copies;
use covers::Covers;
use discs::Discs;
use event_pictures::EventPictures;
use facts::Facts;
use game_covers::{CoverSites, GameCovers};
use gog_games::GogGames;
use home::Home;
use keys::Keys;
use library::{Library, LibraryError};
use local_games::Clients;
use log::Log;
use loopback::{Endpoint, Sessions};
use server::Service;
use shared::Shared;
use steam_games::SteamGames;
use stores::Stores;
use tags::Tags;
use timelines::Timelines;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify};
use tokio::time::{Instant, sleep_until, timeout_at};
use vault::Vault;

mod accounts;
mod appearance;
mod backups;
mod capabilities;
mod cartridges;
mod choices;
mod claude;
mod computer;
mod connections;
mod copies;
mod covers;
mod discs;
mod event_pictures;
mod facts;
mod game_covers;
mod github;
mod gog_games;
mod home;
mod keys;
mod launcher;
mod log;
mod login_agent;
mod makemkv;
mod pictures;
mod plugs;
mod proton;
mod roots;
mod server;
mod shared;
mod steam_games;
mod stores;
mod tags;
mod timelines;
mod vault;

pub use cartridges::Drives;
pub use computer::Computer;
pub use connections::Connections;
pub use covers::FilmSite;
pub use event_pictures::{PictureSites, Reach};
pub use facts::FactSites;
pub use gog_games::GogOptions;
pub use home::{ask_home, ask_to_quit, put_in_front, tell_tv_app};
pub use launcher::ThisComputer;
pub use pictures::PictureFinder;
pub use roots::{Root, look_for_games, read_roots};
pub use shared::SharedSite;
pub use steam_games::SteamOptions;
pub use stores::StoreSites;
pub use vault::Lock;

pub type Failure = Box<dyn std::error::Error + Send + Sync>;

/// A new drive or game shows up within this time.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);

/// How often to look at what Steam does and which drives are there. Somebody who waits for a game sees more.
const CALM: Duration = Duration::from_secs(10);
const BUSY: Duration = Duration::from_secs(2);

const CLOSING: Duration = Duration::from_millis(500);
/// A busy TV app asks for news a little later. One that finds no service would start another.
const TELLING: Duration = Duration::from_secs(5);

/// Where the TV app finds the address and secret of the service.
pub fn endpoint_file(data: &Path) -> PathBuf {
    data.join("core.endpoint.json")
}

/// Where the TV app of a finished build keeps its library. `godot/project.godot` names the folder.
pub fn usual_data() -> Option<PathBuf> {
    let folder = |name: &str| {
        let folder = PathBuf::from(std::env::var_os(name)?);
        folder.is_absolute().then_some(folder)
    };
    let all_apps = if cfg!(windows) {
        folder("APPDATA")
    } else if cfg!(target_os = "macos") {
        folder("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        folder("XDG_DATA_HOME").or_else(|| Some(folder("HOME")?.join(".local/share")))
    };
    Some(all_apps?.join("Media Center/library"))
}

/// Whether a service has this folder.
pub fn is_running(data: &Path) -> std::io::Result<bool> {
    let lock = match File::open(data.join("core.lock")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        lock => lock?,
    };
    match lock.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Where Claude answers. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct ClaudeSite(pub String);

impl Default for ClaudeSite {
    fn default() -> Self {
        Self("https://api.anthropic.com".into())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub drives: Drives,
    /// Brings up the TV app as well.
    pub show_tv: bool,
    /// Answers the remote's Home button. Only one program on a computer can.
    pub home_button: bool,
    /// Where covers of films come from, once the owner has a key.
    pub film_site: FilmSite,
    /// Where facts about games come from.
    pub fact_sites: FactSites,
    pub store_sites: StoreSites,
    /// Where pictures for the events of histories come from.
    pub picture_sites: PictureSites,
    pub claude_site: ClaudeSite,
    pub shared_site: SharedSite,
    /// The program that shows the stores' own pages, with its first arguments, instead of the usual one.
    pub store_window: Option<Vec<OsString>>,
    /// The computer itself, where the whole system is ours.
    pub computer: Computer,
    /// What encrypts keys and sign-ins.
    pub lock: Lock,
    /// What gets the games of a GOG account.
    pub gog: GogOptions,
    pub steam: SteamOptions,
    /// For films on a system that is all ours.
    pub films: FilmFolder,
}

/// Where saved discs and other films go.
#[derive(Clone, Debug)]
pub struct FilmFolder(pub Option<PathBuf>);

impl Default for FilmFolder {
    fn default() -> Self {
        Self(std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Films")))
    }
}

/// Runs until something fails. `Ok(None)` means that another one has this folder already.
pub async fn run(
    data: &Path,
    launcher: impl Launcher + 'static,
    options: Options,
) -> Result<Option<()>, Failure> {
    fs::create_dir_all(data)?;
    let lock = File::create(data.join("core.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }
    // One that was cut off left its address behind, and nobody answers there.
    let _ = fs::remove_file(endpoint_file(data));
    let library = Arc::new(Mutex::new(Library::open(data).await?));
    library.lock().await.first_profile().await?;
    let broker = Arc::new(Broker::new(library.clone(), launcher).await?);
    let log = Arc::new(Log::open(data));
    let tags = Arc::new(Tags::open(data, log.clone())?);
    let themes = appearance::Themes::open(data)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let endpoint = Endpoint::new(listener.local_addr()?)?;
    endpoint.publish(&endpoint_file(data))?;
    let home = Arc::new(Home::new(data, log.clone()));
    let cartridges = Arc::new(Cartridges::new(options.drives.clone()));
    let discs = Arc::new(Discs::new(options.drives.clone()));
    let backups = Arc::new(Backups::new(
        data,
        library.clone(),
        discs.clone(),
        log.clone(),
    ));
    // Before the first look for films, which would find a copy that was just put in its place.
    backups.recover().await?;
    let claude_site = options.claude_site.0;
    let vault = Arc::new(Vault::open(data, options.lock, log.clone()));
    let keys = Arc::new(Keys::new(
        data,
        vault.clone(),
        &options.film_site.api,
        &claude_site,
        &options.shared_site.api,
        &options.fact_sites,
    ));
    let game_covers = GameCovers::new(
        data,
        CoverSites {
            gog_games: options.fact_sites.gog_games.clone(),
            gog_pictures: options.store_sites.gog_pictures.clone(),
            steam_details: options.fact_sites.steam_details.clone(),
            steam_pictures: options.store_sites.steam_pictures.clone(),
        },
    )?;
    let facts = Facts::new(data, options.fact_sites, keys.clone())?;
    let event_pictures = Arc::new(EventPictures::new(data, options.picture_sites)?);
    let shared = Shared::new(
        data.join("timelines"),
        options.shared_site,
        keys.clone(),
        library.clone(),
        log.clone(),
    );
    if let Err(error) = keys.settle() {
        log.problem("the keys", &error);
    }
    let timelines = Arc::new(Timelines::open(
        data,
        &claude_site,
        shared,
        keys.clone(),
        library.clone(),
        log.clone(),
    )?);
    let look_now = Arc::new(Notify::new());
    let covers = Arc::new(Covers::new(data, keys.clone(), options.film_site));
    let stores = Arc::new(Stores::new(
        data,
        options.store_sites,
        vault.clone(),
        options.store_window,
    )?);
    if let Err(error) = stores.visits.take_in_cookies() {
        log.problem("locking the sign-ins", &error);
    }
    let gog = GogGames::open(
        data,
        options.gog,
        look_now.clone(),
        vault.clone(),
        log.clone(),
    )?;
    let gog = Arc::new(gog);
    let steam = Arc::new(SteamGames::open(data, options.steam));
    let accounts = Arc::new(Accounts::new(
        gog.clone(),
        steam.clone(),
        stores.clone(),
        library.clone(),
        look_now.clone(),
        log.clone(),
    ));
    let is_ours = options.computer.is_ours();
    let films = options.films.0.filter(|_| is_ours);
    let tools = options.computer.connections.clone();
    let quit = Arc::new(Notify::new());
    let told = Arc::new(Notify::new());
    let router = server::router(Service {
        library: library.clone(),
        broker: broker.clone(),
        tags: tags.clone(),
        themes,
        home: home.clone(),
        cartridges: cartridges.clone(),
        copies: Arc::new(Copies::new(
            gog.clone(),
            cartridges.clone(),
            library.clone(),
            log.clone(),
        )),
        discs: discs.clone(),
        backups,
        covers: covers.clone(),
        keys,
        timelines: timelines.clone(),
        look_now: look_now.clone(),
        event_pictures: event_pictures.clone(),
        stores,
        computer: options.computer,
        accounts: accounts.clone(),
        endpoint,
        data: data.into(),
        quit: quit.clone(),
        told: told.clone(),
        log: log.clone(),
        sessions: Sessions::default(),
    });
    let show = async {
        if options.show_tv
            && let Err(error) = home.bring_up(&library).await
        {
            log.problem("the TV app", &error);
        }
        if options.home_button {
            home.listen(&library).await;
        }
        std::future::pending::<()>().await
    };
    tokio::select! {
        result = axum::serve(listener, router) => result?,
        result = keep_up(data, &library, &covers, &game_covers, &facts, &timelines, &look_now, &log) => result?,
        result = cartridges.watch(&library) => result?,
        result = discs.watch(&library) => result?,
        // Leaves a moment for the reply, and for the TV app to close.
        () = async {
            quit.notified().await;
            let _ = tokio::time::timeout(TELLING, told.notified()).await;
            tokio::time::sleep(CLOSING).await;
        } => {}
        () = tags.watch(&library, &broker, &home) => {}
        () = timelines.work() => {}
        () = gog.work() => {}
        () = vault.work() => {}
        () = accounts.work() => {}
        () = timelines.look_for_shared() => {}
        () = event_pictures.work(&library, &log) => {}
        () = show => {}
        () = follow_computer(data, &steam, &options.drives, films, &look_now, &log) => {}
        () = plugs::Plugs::default().watch(tools, &log), if is_ours && cfg!(target_os = "linux") => {}
    }
    vault.settle(true);
    Ok(Some(()))
}

/// Notices new games of Steam, new films, and drives that come and go, so that nobody has to ask for a look.
async fn follow_computer(
    data: &Path,
    steam: &Arc<SteamGames>,
    drives: &Drives,
    films: Option<PathBuf>,
    look_now: &Notify,
    log: &Log,
) {
    let mut before = None;
    let mut last_problem = String::new();
    loop {
        let (folder, steam_here) = (data.to_owned(), steam.clone());
        let (drives, films) = (drives.clone(), films.clone());
        let looked = tokio::task::spawn_blocking(move || {
            let usual = roots::Usual {
                steam: steam_here.libraries(),
                drives: drives.list(),
                films,
            };
            let added = roots::add_usual(&folder, &usual);
            let connected: Vec<PathBuf> = usual.drives.into_iter().map(|one| one.path).collect();
            (
                added,
                steam_here.here(),
                connected,
                roots::film_folders(&folder),
            )
        });
        let Ok((added, here, connected, films_then)) = looked.await else {
            tokio::time::sleep(CALM).await;
            continue;
        };
        let problem = added.as_ref().err().map(ToString::to_string);
        if let Err(error) = &added
            && problem.as_ref() != Some(&last_problem)
        {
            log.problem("the folders with games and films", error);
        }
        last_problem = problem.unwrap_or_default();
        // The person answered Steam's question, so Media Center shows how far it is.
        if steam.settle(&here) {
            tokio::spawn(home::put_in_front());
        }
        let is_busy = steam.is_waiting() || !here.downloads.is_empty();
        let now = Some((here.installed, connected, films_then));
        if added.unwrap_or(false) || (before.is_some() && before != now) {
            look_now.notify_one();
        }
        before = now;
        tokio::select! {
            () = tokio::time::sleep(if is_busy { BUSY } else { CALM }) => {}
            () = steam.changed.notified() => {}
        }
    }
}

/// Looks for games now and then. The cached library answers meanwhile.
#[allow(clippy::too_many_arguments)]
async fn keep_up(
    data: &Path,
    library: &Mutex<Library>,
    covers: &Covers,
    game_covers: &GameCovers,
    facts: &Facts,
    timelines: &Timelines,
    look_now: &Notify,
    log: &Log,
) -> Result<(), LibraryError> {
    let mut pictures = PictureFinder::new(Clients::usual());
    loop {
        let next = Instant::now() + LOOK_AGAIN;
        match read_roots(data) {
            Ok(roots) => {
                for root in roots {
                    // Settings can have taken it off the list meanwhile.
                    if !read_roots(data).is_ok_and(|now| now.contains(&root)) {
                        continue;
                    }
                    look_for_games(library, root, &mut pictures).await?;
                }
                log.note("looked for games and films");
                timelines.games_are_known();
            }
            // The shelves stay as they are until the file is right again.
            Err(error) => log.problem("roots.json", &error),
        }
        library.lock().await.forget_old_events().await?;
        // A large library needs more than one turn for its first covers and facts.
        let missing = pictures.missing();
        let covers_then_rest = async {
            let covers = timeout_at(next, covers.look(library, &missing, log));
            let games = timeout_at(next, game_covers.look(library, log));
            let _ = tokio::join!(covers, games, timeout_at(next, facts.look(library, log)));
            sleep_until(next).await;
        };
        tokio::select! {
            () = covers_then_rest => {}
            // Settings changed the folders, a key or who is asked.
            () = look_now.notified() => {}
        }
    }
}
