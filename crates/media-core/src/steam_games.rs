//! The games of the owner's Steam account. Steam's own program installs and starts them, so this only tells it
//! what to do and follows how far it is.
//!
//! The list comes from Steam's website. The sign-in happens on its own page, in the window for the stores, which
//! keeps it like any browser. That window also asks for the games, so this service never gets the sign-in.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::Error;
use std::path::{Path, PathBuf};
use std::sync::{Mutex as Quick, MutexGuard};
use std::time::{Duration, Instant};

use contracts::{AccountGame, GameTask, StoreName, TaskState};
use library::Owned;
use local_games::{Contents, Download, Seen, scan, steam_downloads, steam_libraries};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::roots::read_roots;

/// Somebody left Steam's question without an answer.
const FORGOTTEN: Duration = Duration::from_secs(10 * 60);

/// Where Steam answers. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct SteamOptions {
    /// Its page for the sign-in, which leads to another one of its pages.
    pub sign_in: String,
    /// Any page of the same site that says who is signed in.
    pub about: String,
    /// Renews an old sign-in.
    pub renew: String,
    /// The folder of Steam's own program.
    pub folder: Option<PathBuf>,
    /// Gets Steam's addresses, such as `steam://install/620`, instead of Steam.
    pub program: Option<Vec<OsString>>,
}

impl Default for SteamOptions {
    fn default() -> Self {
        Self {
            sign_in: "https://store.steampowered.com/login/?redir=about%2F".into(),
            about: "https://store.steampowered.com/about/".into(),
            renew: "https://login.steampowered.com/jwt/ajaxrefresh".into(),
            folder: std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".local/share/Steam")),
            program: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SteamError {
    #[error("Steam could not be opened.")]
    NoSteam,
    #[error("Steam looks after its updates itself.")]
    NoUpdate,
    #[error(transparent)]
    Io(#[from] Error),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Game {
    id: String,
    title: String,
}

/// What stays when the computer is turned off.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    signed_in: bool,
    owned: Vec<Game>,
}

#[derive(Default)]
struct Now {
    kept: Kept,
    is_current: bool,
    /// What Steam was told, and did not begin yet.
    asked: HashMap<String, (GameTask, Instant)>,
}

/// What Steam has on this computer.
#[derive(Default)]
pub struct Here {
    pub installed: HashSet<String>,
    pub downloads: Vec<Download>,
}

pub struct SteamGames {
    data: PathBuf,
    room: PathBuf,
    options: SteamOptions,
    now: Quick<Now>,
    /// Somebody asked for a game.
    pub changed: Notify,
}

impl SteamGames {
    pub fn open(data: &Path, options: SteamOptions) -> Self {
        let room = data.join("steam");
        let kept = match fs::read(room.join("games.json")) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_default(),
            Err(_) => Kept::default(),
        };
        Self {
            data: data.into(),
            room,
            options,
            now: Quick::new(Now {
                kept,
                ..Now::default()
            }),
            changed: Notify::new(),
        }
    }

    pub fn options(&self) -> &SteamOptions {
        &self.options
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn keep(&self, kept: &Kept) -> Result<(), Error> {
        fs::create_dir_all(&self.room)?;
        let draft = self.room.join("games.tmp");
        fs::write(&draft, serde_json::to_vec(kept)?)?;
        fs::rename(draft, self.room.join("games.json"))
    }

    pub fn is_signed_in(&self) -> bool {
        self.now().kept.signed_in
    }

    pub fn is_current(&self) -> bool {
        self.now().is_current
    }

    /// What the window for the stores said: `{"games": […]}`, or `{"games": null}` when nobody is signed in any
    /// more. Returns the games that the account has now. Without an answer, or a sign-in, the old list stays.
    pub fn hear(&self, said: &str) -> Result<Option<Vec<Owned>>, SteamError> {
        #[derive(Deserialize)]
        struct Said {
            games: Option<Vec<Game>>,
        }
        let said = said
            .lines()
            .find_map(|line| serde_json::from_str(line).ok());
        let mut now = self.now();
        now.is_current = false;
        match said {
            None => return Ok(None),
            Some(Said { games: None }) => now.kept.signed_in = false,
            Some(Said { games: Some(games) }) => {
                now.is_current = true;
                now.kept.signed_in = true;
                now.kept.owned = games;
                now.kept.owned.sort_by_key(|game| game.title.to_lowercase());
            }
        }
        self.keep(&now.kept)?;
        let owned = now.kept.owned.iter().map(|game| Owned {
            external_id: game.id.clone(),
            title: game.title.clone(),
        });
        Ok(now.is_current.then(|| owned.collect()))
    }

    /// The games stay. Only the sign-in goes.
    pub fn sign_out(&self) -> Result<(), SteamError> {
        let mut now = self.now();
        now.is_current = false;
        now.kept = Kept::default();
        Ok(self.keep(&now.kept)?)
    }

    /// The libraries of Steam's own program that are connected now.
    pub fn libraries(&self) -> Vec<PathBuf> {
        let Some(steam) = &self.options.folder else {
            return Vec::new();
        };
        let mut all = vec![steam.clone()];
        for library in steam_libraries(steam).unwrap_or_default() {
            let real = library.canonicalize().unwrap_or(library);
            if !all
                .iter()
                .any(|known| known.canonicalize().is_ok_and(|known| known == real))
            {
                all.push(real);
            }
        }
        all.retain(|library| library.join("steamapps").is_dir());
        all
    }

    pub fn here(&self) -> Here {
        let mut here = Here::default();
        let mut folders = self.libraries();
        for root in read_roots(&self.data).unwrap_or_default() {
            if root.contents == Contents::Steam && !folders.contains(&root.path) {
                folders.push(root.path);
            }
        }
        for folder in folders {
            if let Seen::Games { found, .. } = scan(&folder, &Contents::Steam) {
                let ids = found.into_iter().map(|game| game.external_id);
                here.installed.extend(ids);
            }
            here.downloads.extend(steam_downloads(&folder));
        }
        here
    }

    /// Without the IDs of the library, which the caller adds. `busy` leaves out games that nothing happens to.
    pub fn games(&self, busy: bool) -> Vec<AccountGame> {
        let here = self.here();
        let now = self.now();
        let entry = |id: &str, title: &str| AccountGame {
            store: StoreName::Steam,
            id: id.to_owned(),
            title: title.to_owned(),
            installed: here.installed.contains(id),
            work_id: None,
            task: None,
            state: None,
            percent: None,
            reason: None,
        };
        let mut games: Vec<AccountGame> = here
            .downloads
            .iter()
            .map(|download| AccountGame {
                task: Some(GameTask::Install),
                state: Some(TaskState::Running),
                percent: download.percent,
                ..entry(&download.external_id, &download.title)
            })
            .collect();
        for game in &now.kept.owned {
            if games.iter().any(|other| other.id == game.id) {
                continue;
            }
            let asked = now.asked.get(&game.id);
            if let Some((task, _)) = asked {
                games.push(AccountGame {
                    task: Some(*task),
                    state: Some(TaskState::Waiting),
                    reason: Some("Steam asks you first.".into()),
                    ..entry(&game.id, &game.title)
                });
            } else if !busy {
                games.push(entry(&game.id, &game.title));
            }
        }
        games
    }

    /// Tells Steam what to do, which then asks the person. Returns false for a game that the account doesn't
    /// have, and for one that Steam is getting already.
    pub fn ask(&self, id: &str, task: Option<GameTask>) -> Result<bool, SteamError> {
        let address = match task {
            Some(GameTask::Install) => format!("steam://install/{id}"),
            Some(GameTask::Remove) => format!("steam://uninstall/{id}"),
            Some(GameTask::Update) => return Err(SteamError::NoUpdate),
            // Only Steam can stop what it does, on its page for downloads.
            None => "steam://open/downloads".into(),
        };
        let here = self.here();
        let is_known = self.now().kept.owned.iter().any(|game| game.id == id)
            || here.installed.contains(id)
            || self
                .here()
                .downloads
                .iter()
                .any(|one| one.external_id == id);
        if !is_known {
            return Ok(false);
        }
        self.tell(&address).map_err(|_| SteamError::NoSteam)?;
        let mut now = self.now();
        now.asked.remove(id);
        if let Some(task) = task {
            now.asked.insert(id.to_owned(), (task, Instant::now()));
        }
        drop(now);
        self.changed.notify_one();
        Ok(true)
    }

    fn tell(&self, address: &str) -> std::io::Result<()> {
        let Some((program, first)) = self.options.program.as_deref().and_then(<[_]>::split_first)
        else {
            return desktop::tell_steam(address);
        };
        let mut child = std::process::Command::new(program)
            .args(first)
            .arg(address)
            .spawn()?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    /// Forgets what Steam was told once it does it, and returns whether that happened now.
    pub fn settle(&self, here: &Here) -> bool {
        let mut began = false;
        self.now().asked.retain(|id, (task, since)| {
            let is_done = match task {
                GameTask::Install => {
                    here.installed.contains(id)
                        || here.downloads.iter().any(|one| one.external_id == *id)
                }
                _ => !here.installed.contains(id),
            };
            began |= is_done;
            !is_done && since.elapsed() < FORGOTTEN
        });
        began
    }

    pub fn is_waiting(&self) -> bool {
        !self.now().asked.is_empty()
    }
}

impl SteamError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoSteam => "NO_STEAM",
            Self::NoUpdate => "NOT_SUPPORTED",
            Self::Io(_) => "FAILED",
        }
    }
}
