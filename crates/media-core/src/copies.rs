//! Puts an installed GOG game on a drive, which then is a cartridge. GOG's games have no copy protection, so a
//! copy of the folder is all that it takes.

use std::fs::{self, File};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex as Quick, MutexGuard};

use contracts::{CopiesView, CopyGame, CopyState, CopyView, InstalledGame, RegisterCartridge};
use library::Library;
use local_games::gog_task;
use tokio::sync::Mutex;

use crate::cartridges::{CartridgeError, Cartridges, blocking};
use crate::gog_games::GogGames;
use crate::log::Log;

/// One of the folders where a cartridge has its games.
const GAMES: &str = "Games";
/// Nobody looks for games in here.
const DRAFT: &str = ".media-center-copy";
const PIECE: usize = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error(transparent)]
    Cartridge(#[from] CartridgeError),
    #[error("Another game is being copied.")]
    Busy,
    #[error("That game is not on this computer any more.")]
    NoGame,
}

#[derive(Clone)]
struct Job {
    title: String,
    drive: String,
    state: CopyState,
    reason: Option<String>,
    progress: Arc<Progress>,
}

#[derive(Default)]
struct Progress {
    all: AtomicU64,
    done: AtomicU64,
    stop: AtomicBool,
}

pub struct Copies {
    gog: Arc<GogGames>,
    cartridges: Arc<Cartridges>,
    library: Arc<Mutex<Library>>,
    job: Quick<Option<Job>>,
    log: Arc<Log>,
}

impl Copies {
    pub fn new(
        gog: Arc<GogGames>,
        cartridges: Arc<Cartridges>,
        library: Arc<Mutex<Library>>,
        log: Arc<Log>,
    ) -> Self {
        Self {
            gog,
            cartridges,
            library,
            job: Quick::new(None),
            log,
        }
    }

    fn job(&self) -> MutexGuard<'_, Option<Job>> {
        self.job.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    pub async fn view(&self) -> std::result::Result<CopiesView, CopyError> {
        let gog = self.gog.clone();
        let installed = blocking(move || gog.installed()).await;
        let mut games: Vec<InstalledGame> = installed
            .map_err(CartridgeError::from)?
            .into_iter()
            .map(|(id, there)| InstalledGame {
                id,
                title: there.title,
            })
            .collect();
        games.sort_by_cached_key(|game| (game.title.to_lowercase(), game.id.clone()));
        let current = self.job().as_ref().map(|job| {
            let (all, done) = (
                job.progress.all.load(Relaxed),
                job.progress.done.load(Relaxed),
            );
            CopyView {
                title: job.title.clone(),
                drive: job.drive.clone(),
                state: job.state,
                percent: (done.min(all) * 100).checked_div(all).unwrap_or(0) as u8,
                reason: job.reason.clone(),
            }
        });
        Ok(CopiesView { games, current })
    }

    /// Starts a copy. The owner asked for the cartridge, so the drive becomes one at the end.
    pub async fn start(self: &Arc<Self>, asked: CopyGame) -> std::result::Result<(), CopyError> {
        let volume = self.cartridges.volume(&asked.drive_id).await?;
        let (gog, id) = (self.gog.clone(), asked.game_id.clone());
        let there = blocking(move || gog.installed().remove(&id)).await;
        let there = there
            .map_err(CartridgeError::from)?
            .ok_or(CopyError::NoGame)?;
        // Before it copies for an hour.
        let (folder, id) = (there.folder.clone(), asked.game_id.clone());
        let task = blocking(move || {
            let name = folder.file_name()?.to_str()?;
            gog_task(folder.parent()?, name, &id).ok()
        });
        let task = task.await.map_err(CartridgeError::from)?;
        task.ok_or(CartridgeError::CannotPlay)?;
        let progress = Arc::new(Progress::default());
        {
            let mut job = self.job();
            if job
                .as_ref()
                .is_some_and(|job| job.state == CopyState::Running)
            {
                return Err(CopyError::Busy);
            }
            *job = Some(Job {
                title: there.title.clone(),
                drive: volume.name.clone(),
                state: CopyState::Running,
                reason: None,
                progress: progress.clone(),
            });
        }
        let this = self.clone();
        tokio::spawn(async move {
            let drive = volume.path.clone();
            let copied = blocking(move || copy_game(&there.folder, &drive, &progress)).await;
            let result = match copied.map_err(Error::other).flatten() {
                Ok(()) => this
                    .approve(&asked)
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(reason(&error)),
            };
            let (state, reason) = match result {
                Ok(()) => (CopyState::Done, None),
                Err(reason) => (CopyState::Failed, Some(reason)),
            };
            if let Some(job) = this.job().as_mut() {
                job.state = state;
                job.reason = reason;
            }
            if let Err(error) = this.library.lock().await.devices_changed().await {
                this.log.problem("the copy of a game", &error);
            }
        });
        Ok(())
    }

    async fn approve(&self, asked: &CopyGame) -> std::result::Result<(), CartridgeError> {
        let games = self
            .cartridges
            .games(&self.library, &asked.drive_id)
            .await?;
        let game = games
            .into_iter()
            .find(|game| game.gog.as_ref() == Some(&asked.game_id))
            .ok_or(CartridgeError::Gone)?;
        let wanted = RegisterCartridge {
            drive_id: asked.drive_id.clone(),
            game_id: game.id,
            work_id: game.work_id,
        };
        self.cartridges.register(&self.library, &wanted).await
    }

    /// Stops a copy that runs, or forgets how the last one ended.
    pub fn clear(&self) {
        let mut job = self.job();
        match job.as_ref() {
            Some(running) if running.state == CopyState::Running => {
                running.progress.stop.store(true, Relaxed);
            }
            _ => *job = None,
        }
    }
}

/// For the owner.
fn reason(error: &Error) -> String {
    match error.kind() {
        ErrorKind::Interrupted => "You stopped it.".into(),
        ErrorKind::AlreadyExists => "This game is on the drive already.".into(),
        ErrorKind::StorageFull => "There is not enough room on the drive.".into(),
        ErrorKind::FileTooLarge => {
            "One of its files is too large for this drive. Format the drive as exFAT first.".into()
        }
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            "Media Center may not write on this drive.".into()
        }
        _ => format!("It could not be copied: {error}."),
    }
}

/// The game gets its name on the drive in one step, once all of it is there.
fn copy_game(game: &Path, drive: &Path, progress: &Progress) -> Result<()> {
    let name = game.file_name().ok_or(ErrorKind::InvalidInput)?;
    let place = drive.join(GAMES).join(name);
    if place.exists() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let mut files = Vec::new();
    let bytes = list(game, Path::new(""), &mut files)?;
    progress.all.store(bytes, Relaxed);
    if desktop::free_space(drive).is_some_and(|free| free < bytes) {
        return Err(ErrorKind::StorageFull.into());
    }
    let draft = drive.join(DRAFT);
    remove(&draft)?;
    let result = copy_files(game, &draft, &files, progress).and_then(|()| {
        fs::create_dir_all(drive.join(GAMES))?;
        fs::rename(&draft, &place)
    });
    if result.is_err() {
        // The drive may be gone.
        let _ = remove(&draft);
    }
    result
}

fn remove(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Every folder and file below `part`, and how much they hold. Links to folders are left out, because they
/// could go round in a circle.
fn list(game: &Path, part: &Path, found: &mut Vec<(PathBuf, bool)>) -> Result<u64> {
    let mut bytes = 0;
    for entry in fs::read_dir(game.join(part))? {
        let entry = entry?;
        let below = part.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            found.push((below.clone(), true));
            bytes += list(game, &below, found)?;
        } else if let Ok(file) = fs::metadata(entry.path())
            && file.is_file()
        {
            found.push((below, false));
            bytes += file.len();
        }
    }
    Ok(bytes)
}

fn copy_files(
    game: &Path,
    draft: &Path,
    files: &[(PathBuf, bool)],
    progress: &Progress,
) -> Result<()> {
    fs::create_dir(draft)?;
    let mut piece = vec![0; PIECE];
    for (below, is_folder) in files {
        let place = draft.join(below);
        if *is_folder {
            fs::create_dir(place)?;
            continue;
        }
        let mut from = File::open(game.join(below))?;
        let mut to = File::create_new(&place)?;
        loop {
            if progress.stop.load(Relaxed) {
                return Err(ErrorKind::Interrupted.into());
            }
            let size = from.read(&mut piece)?;
            if size == 0 {
                break;
            }
            to.write_all(&piece[..size])?;
            progress.done.fetch_add(size as u64, Relaxed);
        }
        // Somebody may pull the drive out as soon as it says that it is done.
        to.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A program for Linux needs its right to run. Not every drive knows such rights.
            let mode = from.metadata()?.permissions().mode();
            let _ = fs::set_permissions(&place, fs::Permissions::from_mode(mode | 0o600));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_on_the_drive_as_a_whole_or_not_at_all() {
        let room = std::env::temp_dir().join(format!("copies-{}", std::process::id()));
        let (game, drive) = (room.join("Tide"), room.join("drive"));
        fs::create_dir_all(game.join("data/empty")).unwrap();
        fs::create_dir_all(&drive).unwrap();
        fs::write(game.join("tide.exe"), "program").unwrap();
        fs::write(game.join("data/big"), vec![7; PIECE + 5]).unwrap();

        let stopped = Progress::default();
        stopped.stop.store(true, Relaxed);
        let error = copy_game(&game, &drive, &stopped).unwrap_err();
        assert_eq!(reason(&error), "You stopped it.");
        assert_eq!(fs::read_dir(&drive).unwrap().count(), 0);

        // The computer stopped halfway the last time.
        fs::create_dir_all(drive.join(DRAFT).join("data")).unwrap();
        let progress = Progress::default();
        copy_game(&game, &drive, &progress).unwrap();
        assert_eq!(progress.all.load(Relaxed), PIECE as u64 + 12);
        assert_eq!(progress.done.load(Relaxed), PIECE as u64 + 12);
        let copy = drive.join("Games/Tide");
        assert_eq!(fs::read(copy.join("data/big")).unwrap().len(), PIECE + 5);
        assert!(copy.join("data/empty").is_dir() && !drive.join(DRAFT).exists());
        let error = copy_game(&game, &drive, &progress).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        let _ = fs::remove_dir_all(&room);
    }
}
