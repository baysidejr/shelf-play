//! Gets the games of the owner's GOG account without GOG Galaxy, which has no version for Linux. The program
//! gogdl downloads, updates and repairs them: <https://github.com/Heroic-Games-Launcher/heroic-gogdl>. The
//! sign-in happens on GOG's own page, in the window for the stores.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::{Error, ErrorKind};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as Quick, MutexGuard};
use std::time::Duration;

use contracts::{AccountGame, AddFolder, FolderContents, GameTask, StoreName, TaskState};
use library::Owned;
use local_games::{Contents, Seen, scan};
use reqwest::Client;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::Notify;
use tokio::time::timeout;

use crate::log::Log;
use crate::roots::{Root, add_folder, read_roots};
use crate::vault::Vault;

const ANSWER: Duration = Duration::from_secs(15);
/// GOG gives 50 games on a page.
const MOST_PAGES: u32 = 200;
/// The name in the vault.
const SIGN_IN: &str = "gog-sign-in";
const DOWNLOADS: &str = ".media-center-downloads";

/// Where GOG answers, and what gets its games. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct GogOptions {
    /// gogdl with its first arguments, instead of the one that came along.
    pub program: Option<Vec<OsString>>,
    /// Its page for the sign-in.
    pub sign_in: String,
    /// Where that leads. The address ends with a code that gogdl needs.
    pub signed_in: String,
    pub owned: String,
    /// Where games go if the owner has no folder for them.
    pub folder: Option<PathBuf>,
}

impl Default for GogOptions {
    fn default() -> Self {
        // The one that GOG Galaxy has, as GOG offers no other.
        let client = "46899977096215655";
        let back = "https%3A%2F%2Fembed.gog.com%2Fon_login_success%3Forigin%3Dclient";
        Self {
            program: None,
            sign_in: format!(
                "https://auth.gog.com/auth?client_id={client}&redirect_uri={back}&response_type=code&layout=client2"
            ),
            signed_in: "https://embed.gog.com/on_login_success".into(),
            owned: "https://embed.gog.com/account/getFilteredProducts".into(),
            folder: std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Games/GOG")),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GogError {
    #[error("The program that gets GOG games is not on this computer.")]
    NoProgram,
    #[error("GOG did not accept the sign-in. Try again.")]
    NoSignIn,
    #[error("GOG could not be asked: {0}")]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] Error),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Game {
    id: String,
    title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Queued {
    id: String,
    title: String,
    task: GameTask,
    #[serde(skip)]
    percent: Option<u8>,
    /// It failed, for this reason.
    reason: Option<String>,
}

/// What stays when the computer is turned off.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    owned: Vec<Game>,
    queue: Vec<Queued>,
}

#[derive(Default)]
struct Now {
    kept: Kept,
    /// GOG said since the start what the owner has.
    is_current: bool,
    running: Option<String>,
}

pub struct GogGames {
    data: PathBuf,
    /// For the sign-in and what stays.
    room: PathBuf,
    program: Option<Vec<OsString>>,
    options: GogOptions,
    client: Client,
    now: Quick<Now>,
    /// The queue changed.
    changed: Notify,
    stop: Notify,
    look_now: Arc<Notify>,
    vault: Arc<Vault>,
    log: Arc<Log>,
}

/// An installed game, and the folder with it.
pub struct There {
    pub title: String,
    root: Root,
    pub folder: PathBuf,
}

impl GogGames {
    pub fn open(
        data: &Path,
        options: GogOptions,
        look_now: Arc<Notify>,
        vault: Arc<Vault>,
        log: Arc<Log>,
    ) -> Result<Self, GogError> {
        let room = data.join("gog");
        let kept = match fs::read(room.join("games.json")) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_default(),
            Err(_) => Kept::default(),
        };
        Ok(Self {
            data: data.into(),
            room,
            program: options.program.clone().or_else(usual_program),
            options,
            client: Client::builder()
                .timeout(ANSWER)
                .redirect(Policy::none())
                .build()?,
            now: Quick::new(Now {
                kept,
                ..Now::default()
            }),
            changed: Notify::new(),
            stop: Notify::new(),
            look_now,
            vault,
            log,
        })
    }

    pub fn is_set_up(&self) -> bool {
        self.program.is_some()
    }

    /// The page for the sign-in, and where it ends.
    pub fn sign_in_page(&self) -> (&str, &str) {
        (&self.options.sign_in, &self.options.signed_in)
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Where it was before the vault, and still is without one.
    fn sign_in_file(&self) -> PathBuf {
        self.room.join("sign-in.json")
    }

    fn keep(&self, kept: &Kept) -> Result<(), Error> {
        fs::create_dir_all(&self.room)?;
        let draft = self.room.join("games.tmp");
        fs::write(&draft, serde_json::to_vec(kept)?)?;
        fs::rename(draft, self.room.join("games.json"))
    }

    fn gogdl(&self) -> Result<Command, GogError> {
        let (program, first) = self
            .program
            .as_deref()
            .and_then(<[_]>::split_first)
            .ok_or(GogError::NoProgram)?;
        fs::create_dir_all(&self.room)?;
        // The sign-in is in there.
        #[cfg(unix)]
        fs::set_permissions(&self.room, fs::Permissions::from_mode(0o700))?;
        let mut command = Command::new(program);
        command.args(first).arg("--auth-config-path");
        command
            .arg(self.vault.lend(SIGN_IN, &self.sign_in_file())?)
            // It keeps notes about each game there.
            .env("GOGDL_CONFIG_PATH", &self.room)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::null());
        #[cfg(unix)]
        command.process_group(0);
        Ok(command)
    }

    /// `address` is where GOG's page for the sign-in led to.
    pub async fn sign_in(&self, address: &str) -> Result<(), GogError> {
        let code = address
            .split(['?', '&'])
            .find_map(|part| part.strip_prefix("code="));
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_.~".contains(letter);
        let code = code.and_then(|code| code.split('#').next());
        let code = code.filter(|code| !code.is_empty() && code.chars().all(is_plain));
        self.token(code.ok_or(GogError::NoSignIn)?).await?;
        Ok(())
    }

    /// Without a code, gogdl renews the sign-in that it has.
    async fn token(&self, code: &str) -> Result<String, GogError> {
        #[derive(Deserialize)]
        struct Answer {
            access_token: String,
        }
        let mut command = self.gogdl()?;
        command
            .arg("auth")
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        if !code.is_empty() {
            command.args(["--code", code]);
        }
        let output = timeout(ANSWER, command.output()).await;
        let output = output.map_err(|_| Error::from(ErrorKind::TimedOut))??;
        let said = String::from_utf8_lossy(&output.stdout);
        let end = said.rfind('}').map_or(0, |end| end + 1);
        let answer = said.find('{').and_then(|start| said.get(start..end));
        let answer = serde_json::from_str::<Answer>(answer.unwrap_or_default());
        Ok(answer.map_err(|_| GogError::NoSignIn)?.access_token)
    }

    /// The games stay. Only the sign-in goes.
    pub fn sign_out(&self) -> Result<(), GogError> {
        self.vault.forget(SIGN_IN, &self.sign_in_file())?;
        let mut now = self.now();
        now.is_current = false;
        now.kept.owned.clear();
        now.kept.queue.clear();
        self.keep(&now.kept)?;
        drop(now);
        self.stop.notify_waiters();
        Ok(())
    }

    async fn ask_what_is_owned(&self) -> Result<Vec<Game>, GogError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            total_pages: u32,
            products: Vec<Product>,
        }
        #[derive(Deserialize)]
        struct Product {
            id: u64,
            title: String,
        }
        let token = self.token("").await?;
        let mut owned = Vec::new();
        for page in 1..=MOST_PAGES {
            let asked = self.client.get(&self.options.owned).bearer_auth(&token);
            // 1 stands for games.
            let asked = asked.query(&[("mediaType", 1), ("page", page)]);
            let answer: Page = asked.send().await?.error_for_status()?.json().await?;
            owned.extend(answer.products.into_iter().map(|product| Game {
                id: product.id.to_string(),
                title: product.title,
            }));
            if page >= answer.total_pages {
                break;
            }
        }
        owned.sort_by_key(|game| game.title.to_lowercase());
        Ok(owned)
    }

    pub fn installed(&self) -> HashMap<String, There> {
        let mut all = HashMap::new();
        for root in read_roots(&self.data).unwrap_or_default() {
            if root.contents != Contents::Gog {
                continue;
            }
            if let Seen::Games { found, .. } = scan(&root.path, &root.contents) {
                for game in found {
                    let there = There {
                        title: game.title,
                        folder: root.path.join(&game.relative_path),
                        root: root.clone(),
                    };
                    all.entry(game.external_id).or_insert(there);
                }
            }
        }
        all
    }

    pub fn is_signed_in(&self) -> bool {
        self.vault.is_kept(SIGN_IN, &self.sign_in_file())
    }

    pub fn is_current(&self) -> bool {
        self.now().is_current
    }

    /// Asks GOG what the account has now. `None` without an account, or when GOG does not say.
    pub async fn refresh(&self) -> Option<Vec<Owned>> {
        if !self.is_set_up() || !self.is_signed_in() {
            return None;
        }
        let asked = self.ask_what_is_owned().await;
        // Somebody signed out meanwhile.
        if !self.is_signed_in() {
            return None;
        }
        let mut now = self.now();
        now.is_current = asked.is_ok();
        match asked {
            Ok(owned) => {
                now.kept.owned = owned;
                if let Err(error) = self.keep(&now.kept) {
                    self.log.problem("the list of GOG games", &error);
                }
                let owned = now.kept.owned.iter().map(|game| Owned {
                    external_id: game.id.clone(),
                    title: game.title.clone(),
                });
                Some(owned.collect())
            }
            Err(error) => {
                drop(now);
                self.log.problem("the games at GOG", &error);
                None
            }
        }
    }

    /// Without the IDs of the library, which the caller adds. `busy` leaves out games that nothing happens to.
    pub fn games(&self, busy: bool) -> Vec<AccountGame> {
        let installed = self.installed();
        let now = self.now();
        let mut games: Vec<AccountGame> = now
            .kept
            .queue
            .iter()
            .map(|queued| AccountGame {
                store: StoreName::Gog,
                id: queued.id.clone(),
                title: queued.title.clone(),
                installed: installed.contains_key(&queued.id),
                work_id: None,
                task: Some(queued.task),
                state: Some(match &queued.reason {
                    Some(_) => TaskState::Failed,
                    None if now.running.as_ref() == Some(&queued.id) => TaskState::Running,
                    None => TaskState::Waiting,
                }),
                percent: queued.percent,
                reason: queued.reason.clone(),
            })
            .collect();
        for game in now.kept.owned.iter().filter(|_| !busy) {
            if !games.iter().any(|other| other.id == game.id) {
                games.push(AccountGame {
                    store: StoreName::Gog,
                    id: game.id.clone(),
                    title: game.title.clone(),
                    installed: installed.contains_key(&game.id),
                    work_id: None,
                    task: None,
                    state: None,
                    percent: None,
                    reason: None,
                });
            }
        }
        games
    }

    /// Adds something to do, or takes it back. Returns false for a game that the account doesn't have.
    pub fn ask(&self, id: &str, task: Option<GameTask>) -> Result<bool, GogError> {
        let mut now = self.now();
        let owned = now.kept.owned.iter().find(|game| game.id == id).cloned();
        let Some(game) = owned else {
            return Ok(false);
        };
        let is_running = now.running.as_deref() == Some(id);
        if is_running
            && now
                .kept
                .queue
                .iter()
                .any(|one| one.id == id && Some(one.task) == task)
        {
            return Ok(true);
        }
        now.kept.queue.retain(|queued| queued.id != id);
        now.kept.queue.extend(task.map(|task| Queued {
            id: game.id,
            title: game.title,
            task,
            percent: None,
            reason: None,
        }));
        self.keep(&now.kept)?;
        drop(now);
        if is_running {
            self.stop.notify_waiters();
        }
        self.changed.notify_one();
        Ok(true)
    }

    /// Does one after the other, for as long as the service runs.
    pub async fn work(&self) {
        loop {
            // From here on, so that nobody stops a game in vain.
            let stopped = self.stop.notified();
            let next = {
                let mut now = self.now();
                let next = now.kept.queue.iter().find(|one| one.reason.is_none());
                let next = next.cloned().filter(|_| self.program.is_some());
                now.running = next.as_ref().map(|next| next.id.clone());
                next
            };
            let Some(next) = next else {
                self.changed.notified().await;
                continue;
            };
            let result = match next.task {
                GameTask::Install => self.install(&next, stopped).await,
                GameTask::Update => self.update(&next, stopped).await,
                GameTask::Remove => self.remove(&next).await,
            };
            let mut now = self.now();
            now.running = None;
            let queue = &mut now.kept.queue;
            // Somebody may have taken it back, and asked for something else.
            let place = queue
                .iter()
                .position(|one| one.id == next.id && one.task == next.task);
            match (result, place) {
                (Ok(true), Some(place)) => drop(queue.remove(place)),
                (Err(error), Some(place)) => {
                    self.log.problem("a GOG game", &error);
                    queue[place].reason = Some(error.to_string());
                }
                _ => {}
            }
            if let Err(error) = self.keep(&now.kept) {
                self.log.problem("the list of GOG games", &error);
            }
            drop(now);
            self.look_now.notify_one();
        }
    }

    /// The folder for new games, which the owner can choose in Settings.
    fn destination(&self) -> Result<Root, GogError> {
        let usual = |roots: Vec<Root>| {
            let mut roots = roots.into_iter();
            roots.find(|root| root.contents == Contents::Gog && root.path.is_dir())
        };
        if let Some(root) = usual(read_roots(&self.data)?) {
            return Ok(root);
        }
        let folder = self
            .options
            .folder
            .as_ref()
            .ok_or_else(|| Error::from(ErrorKind::NotFound))?;
        fs::create_dir_all(folder)?;
        let wanted = AddFolder {
            path: folder.to_string_lossy().into_owned(),
            contents: Some(FolderContents::Gog),
        };
        add_folder(&self.data, &wanted).map_err(Error::other)?;
        usual(read_roots(&self.data)?).ok_or_else(|| Error::from(ErrorKind::NotFound).into())
    }

    /// A game grows in a folder of its own, where nothing finds half of it, and moves once it is whole.
    async fn install(&self, game: &Queued, stopped: impl Future) -> Result<bool, GogError> {
        if self.installed().contains_key(&game.id) {
            return Ok(true);
        }
        let root = self.destination()?;
        let growing = root.path.join(DOWNLOADS).join(&game.id);
        fs::create_dir_all(&growing)?;
        if !self.run("download", game, &growing, stopped).await? {
            // What somebody takes back doesn't come again.
            if !self.now().kept.queue.iter().any(|one| one.id == game.id) {
                fs::remove_dir_all(&growing)?;
            }
            return Ok(false);
        }
        let info = format!("goggame-{}.info", game.id);
        let inner = growing.read_dir()?.flatten().map(|entry| entry.path());
        let whole = [growing.clone()].into_iter().chain(inner);
        let whole = whole
            .into_iter()
            .find(|folder| folder.join(&info).is_file());
        let whole =
            whole.ok_or_else(|| Error::other("GOG has no version of this game for Windows."))?;
        let name = match whole.file_name() {
            Some(name) if whole != growing => name.to_string_lossy().into_owned(),
            _ => game.id.clone(),
        };
        let mut place = root.path.join(&name);
        if place.exists() {
            place = root.path.join(format!("{name} {}", game.id));
        }
        fs::rename(&whole, place)?;
        let _ = fs::remove_dir_all(&growing);
        let _ = fs::remove_dir(root.path.join(DOWNLOADS));
        Ok(true)
    }

    async fn update(&self, game: &Queued, stopped: impl Future) -> Result<bool, GogError> {
        let there = self.installed().remove(&game.id);
        let there = there.ok_or_else(|| Error::other("It is not on this computer."))?;
        self.run("repair", game, &there.folder, stopped).await
    }

    async fn remove(&self, game: &Queued) -> Result<bool, GogError> {
        if let Some(there) = self.installed().remove(&game.id) {
            // A link could lead to something else, and a game is always below its folder.
            let (root, folder) = (
                there.root.path.canonicalize()?,
                there.folder.canonicalize()?,
            );
            if folder == root || !folder.starts_with(&root) {
                return Err(Error::from(ErrorKind::InvalidInput).into());
            }
            fs::remove_dir_all(folder)?;
        }
        Ok(true)
    }

    /// Returns false when it was stopped.
    async fn run(
        &self,
        task: &str,
        game: &Queued,
        folder: &Path,
        stopped: impl Future,
    ) -> Result<bool, GogError> {
        let mut command = self.gogdl()?;
        command.args([
            task,
            &game.id,
            "--platform",
            "windows",
            "--lang",
            "en-US",
            "--with-dlcs",
        ]);
        command.arg("--path").arg(folder);
        command
            .arg("--support")
            .arg(self.room.join("support").join(&game.id));
        let mut child = command.stderr(Stdio::piped()).kill_on_drop(true).spawn()?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| Error::from(ErrorKind::BrokenPipe))?;
        let mut lines = BufReader::new(stderr).lines();
        let mut said = String::new();
        let listen = async {
            while let Ok(Some(line)) = lines.next_line().await {
                if let Some(percent) = percent(&line) {
                    let mut now = self.now();
                    let mut queue = now.kept.queue.iter_mut();
                    if let Some(queued) = queue.find(|one| one.id == game.id) {
                        queued.percent = Some(percent);
                    }
                } else if line.contains("ERROR") || line.contains("CRITICAL") {
                    said = line;
                }
            }
        };
        let is_stopped = tokio::select! {
            () = listen => false,
            _ = stopped => true,
        };
        if is_stopped {
            end(&mut child).await?;
            return Ok(false);
        }
        if child.wait().await?.success() {
            return Ok(true);
        }
        let reason = match said.split_once(": ") {
            _ if said.to_lowercase().contains("space") => "There is not enough room for it.".into(),
            Some((_, why)) => format!("The download stopped: {why}"),
            None => "The download stopped. Try again, and it goes on where it was.".to_owned(),
        };
        Err(Error::other(reason).into())
    }
}

/// Lets it write down how far it is. It can have a program of its own below it.
async fn end(child: &mut tokio::process::Child) -> Result<(), Error> {
    #[cfg(unix)]
    if let Some(id) = child.id() {
        let group = format!("-{id}");
        let _ = Command::new("kill")
            .args(["-TERM", "--", &group])
            .status()
            .await;
        if timeout(Duration::from_secs(10), child.wait()).await.is_ok() {
            return Ok(());
        }
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .status()
            .await;
    }
    child.kill().await
}

/// It says such as `[PROGRESS] INFO: = Progress: 12.34 120/990, Running for: 00:01:02, ETA: 00:03:04`.
fn percent(line: &str) -> Option<u8> {
    let (_, rest) = line.split_once("Progress: ")?;
    let number: f64 = rest.split([' ', '%']).next()?.parse().ok()?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some(number.clamp(0.0, 100.0) as u8)
}

/// In the folder of this service.
fn usual_program() -> Option<Vec<OsString>> {
    let name = format!("gogdl{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe().ok()?.with_file_name(name);
    program.is_file().then(|| vec![program.into()])
}
