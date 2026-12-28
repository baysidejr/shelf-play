//! Saves discs that the owner may copy, through MakeMKV.
//!
//! A copy grows in a hidden folder next to the films, and moves to its place in one step once it was checked.
//! What the job did so far is written down first, so a stop at any moment leaves one film or none.

use std::collections::HashMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use contracts::{BackupMode, BackupPlan, Destination, JobState, JobView, StartBackup};
use domain::Id;
use library::{Job, Library, LibraryError};
use local_games::{Contents, film_in, is_disc};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, oneshot, watch};

use crate::cartridges::blocking;
use crate::discs::{DiscError, Discs, FilmDisc};
use crate::log::Log;
use crate::makemkv::{MakeMkv, makemkv};
use crate::roots::{Root, read_roots};

const KIND: &str = "backup";
/// Films are not looked for in hidden folders.
const STAGING: &str = ".shelf-play";
/// Inside the folder of a job.
const FILM: &str = "film";
/// Says that the copy passed every check.
const CHECKED: &str = "checked";

#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Disc(#[from] DiscError),
    #[error("MakeMKV is not on this computer. Install it, or name it in backup.json.")]
    NoTool,
    #[error("There is no folder with films to save it in. Add one to roots.json.")]
    NoDestination,
    #[error("This drive is saving a disc already.")]
    InUse,
    #[error("It is being put in its place already.")]
    TooLate,
}

/// How a job ended other than well. The words are for the owner.
struct Stopped(JobState, String);

fn failed(reason: impl Into<String>) -> Stopped {
    Stopped(JobState::Failed, reason.into())
}

impl From<std::io::Error> for Stopped {
    fn from(error: std::io::Error) -> Self {
        failed(match error.kind() {
            ErrorKind::StorageFull => "The drive with your films is full.".into(),
            _ => format!("A file could not be used: {error}."),
        })
    }
}

impl From<LibraryError> for Stopped {
    fn from(error: LibraryError) -> Self {
        failed(format!("The library could not be used: {error}."))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Details {
    title: String,
    drive: String,
    mode: BackupMode,
    /// The name of the folder with films, and the new folder in it. Nobody else gets the same one.
    root: String,
    folder: String,
}

impl Details {
    fn of(job: &Job) -> Result<Self, LibraryError> {
        let details = serde_json::from_value(job.details.clone());
        Ok(details.map_err(std::io::Error::from)?)
    }
}

pub struct Backups {
    data: PathBuf,
    library: Arc<Mutex<Library>>,
    discs: Arc<Discs>,
    /// The jobs that can still be stopped.
    cancels: Mutex<HashMap<Id, oneshot::Sender<()>>>,
    log: Arc<Log>,
}

impl Backups {
    pub fn new(
        data: &Path,
        library: Arc<Mutex<Library>>,
        discs: Arc<Discs>,
        log: Arc<Log>,
    ) -> Self {
        Self {
            data: data.into(),
            library,
            discs,
            cancels: Mutex::default(),
            log,
        }
    }

    /// Settles what an earlier run left open. Call this before anything looks for films or starts a job.
    pub async fn recover(&self) -> Result<(), LibraryError> {
        let jobs = self.library.lock().await.jobs().await?;
        for job in jobs.into_iter().filter(|job| job.state.is_active()) {
            let details = Details::of(&job)?;
            let result = if job.state == JobState::Publishing {
                // Everything before the move was checked, so this is only a matter of finishing it.
                self.publish(&job.id, &details).await
            } else {
                let reason = "The computer stopped before it was done. Start again to save it.";
                Err(Stopped(JobState::Interrupted, reason.into()))
            };
            if let Err(Stopped(state, reason)) = result {
                let mut library = self.library.lock().await;
                library
                    .set_job(&job.id, state, job.percent, Some(&reason))
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn plan(&self, disc: &Id) -> Result<BackupPlan, BackupError> {
        let film = self.discs.check(disc).await?;
        if self.tool().map_err(DiscError::Drive)?.is_none() {
            return Err(BackupError::NoTool);
        }
        let destinations: Vec<Destination> = self
            .destinations()
            .into_iter()
            .map(|root| Destination {
                free_bytes: desktop::free_space(&root.path),
                name: root.name,
            })
            .collect();
        if destinations.is_empty() {
            return Err(BackupError::NoDestination);
        }
        let path = film.path.clone();
        Ok(BackupPlan {
            title: film.title,
            bytes: blocking(move || size(&path)).await?,
            destinations,
        })
    }

    /// Starts saving a disc, once. The caller asked the owner before.
    pub async fn start(
        self: &Arc<Self>,
        profile: &Id,
        key: &str,
        asked: &StartBackup,
    ) -> Result<JobView, BackupError> {
        let film = self.discs.check(&asked.disc_id).await?;
        let tool = self.tool().map_err(DiscError::Drive)?;
        let tool = tool.ok_or(BackupError::NoTool)?;
        let mut roots = self.destinations().into_iter();
        let root = roots.find(|root| root.name == asked.destination);
        let root = root.ok_or(BackupError::NoDestination)?;
        let mut cancels = self.cancels.lock().await;
        let mut library = self.library.lock().await;
        let mut taken = Vec::new();
        for job in library.jobs().await? {
            let other = Details::of(&job)?;
            if job.state.is_active() && other.drive == film.device {
                // The same press again, or a second one.
                return if job.id == library.job_called(profile, KIND, key)? {
                    Ok(view(&job)?)
                } else {
                    Err(BackupError::InUse)
                };
            }
            if job.state.is_active() && other.root == root.name {
                taken.push(other.folder);
            }
        }
        let details = Details {
            folder: free_name(&root.path, &film.title, &taken),
            title: film.title.clone(),
            drive: film.device.clone(),
            mode: asked.mode,
            root: root.name.clone(),
        };
        let text = serde_json::to_value(&details).map_err(std::io::Error::from);
        let text = text.map_err(LibraryError::Io)?;
        let (job, is_new) = library.add_job(profile, key, KIND, &text).await?;
        drop(library);
        if is_new {
            let (cancel, cancelled) = oneshot::channel();
            cancels.insert(job.id.clone(), cancel);
            let work = Work {
                id: job.id.clone(),
                disc: asked.disc_id.clone(),
                film,
                tool,
                root,
                details,
            };
            tokio::spawn(self.clone().run(work, cancelled));
        }
        Ok(view(&job)?)
    }

    pub async fn jobs(&self) -> Result<Vec<JobView>, LibraryError> {
        let jobs = self.library.lock().await.jobs().await?;
        jobs.iter().map(view).collect()
    }

    pub async fn cancel(&self, id: &Id) -> Result<(), BackupError> {
        let cancel = self.cancels.lock().await.remove(id);
        match cancel {
            Some(cancel) => {
                let _ = cancel.send(());
                Ok(())
            }
            None if self.library.lock().await.job(id).await?.state.is_active() => {
                Err(BackupError::TooLate)
            }
            None => Ok(()),
        }
    }

    /// The owner has seen how a job ended. Deletes what is left of a copy that never became a film.
    pub async fn clear(&self, id: &Id) -> Result<(), BackupError> {
        let job = self.library.lock().await.job(id).await?;
        if job.state.is_active() {
            return Err(BackupError::TooLate);
        }
        let details = Details::of(&job)?;
        if let Some(root) = self.root(&details.root) {
            let staging = staging(&root, id);
            blocking(move || remove(&staging)).await??;
        }
        let mut library = self.library.lock().await;
        library
            .set_job(id, JobState::Cleared, job.percent, None)
            .await?;
        Ok(())
    }

    /// Whether a disc in this drive must stay in.
    pub async fn is_using(&self, drive: &str) -> Result<bool, LibraryError> {
        for job in self.library.lock().await.jobs().await? {
            if job.state.is_active() && Details::of(&job)?.drive == drive {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn tool(&self) -> std::io::Result<Option<MakeMkv>> {
        makemkv(&self.data)
    }

    fn destinations(&self) -> Vec<Root> {
        let roots = read_roots(&self.data).unwrap_or_default().into_iter();
        roots
            .filter(|root| root.contents == Contents::Movies && root.path.is_dir())
            .collect()
    }

    fn root(&self, name: &str) -> Option<Root> {
        self.destinations()
            .into_iter()
            .find(|root| root.name == name)
    }

    async fn run(self: Arc<Self>, work: Work, mut cancelled: oneshot::Receiver<()>) {
        let result = tokio::select! {
            result = self.copy(&work) => result,
            _ = &mut cancelled => Err(Stopped(JobState::Cancelled, String::new())),
        };
        // Whoever takes this out first decides whether the job was cancelled.
        let mine = self.cancels.lock().await.remove(&work.id).is_some();
        let result = match result {
            Ok(()) if !mine => Err(Stopped(JobState::Cancelled, String::new())),
            Ok(()) => self.publish(&work.id, &work.details).await,
            Err(stopped) => Err(stopped),
        };
        let Err(Stopped(state, reason)) = result else {
            return;
        };
        if state == JobState::Cancelled {
            let staging = staging(&work.root, &work.id);
            // MakeMKV may take a moment to let go of its file.
            for _ in 0..20 {
                if remove(&staging).is_ok() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
        let reason = Some(reason).filter(|reason| !reason.is_empty());
        let mut library = self.library.lock().await;
        let written = library
            .set_job(&work.id, state, None, reason.as_deref())
            .await;
        if let Err(error) = written {
            self.log.problem("a backup", &error);
        }
    }

    async fn step(&self, id: &Id, state: JobState, percent: Option<u8>) -> Result<(), Stopped> {
        let mut library = self.library.lock().await;
        Ok(library.set_job(id, state, percent, None).await?)
    }

    /// Everything up to a checked copy in the hidden folder.
    async fn copy(&self, work: &Work) -> Result<(), Stopped> {
        self.step(&work.id, JobState::Probing, None).await?;
        let path = work.film.path.clone();
        let bytes = blocking(move || size(&path)).await?;
        if desktop::free_space(&work.root.path).is_some_and(|free| free < bytes) {
            let needed = bytes.div_ceil(1_000_000_000);
            return Err(failed(format!(
                "There is not enough room for it. It needs {needed} GB."
            )));
        }
        let drive = work.tool.drive(&work.film.device).await?;
        let drive = drive.ok_or_else(|| failed("MakeMKV does not see the disc."))?;
        let title = match work.details.mode {
            BackupMode::Disc => None,
            BackupMode::Film => {
                let title = work.tool.main_title(drive).await?;
                Some(title.ok_or_else(|| failed("MakeMKV found no film on the disc."))?)
            }
        };
        let staging = staging(&work.root, &work.id);
        let copy = staging.join(FILM);
        fs::create_dir_all(&copy)?;

        self.step(&work.id, JobState::Running, None).await?;
        let (tell, mut told) = watch::channel(None);
        let saving = work.tool.save(drive, title, &copy, move |percent| {
            tell.send_if_modified(|last| last.replace(percent) != Some(percent));
        });
        let showing = async {
            // Ends with MakeMKV, which holds the other side.
            while told.changed().await.is_ok() {
                let percent = *told.borrow_and_update();
                // Only the number on the screen depends on this.
                let _ = self.step(&work.id, JobState::Running, percent).await;
            }
        };
        let (saved, ()) = tokio::join!(saving, showing);
        let saved = saved?;
        if let Err(message) = saved {
            let hint = match work.details.mode {
                BackupMode::Disc => " Saving only the main film may work.",
                BackupMode::Film => "",
            };
            return Err(failed(format!("MakeMKV says: {message}{hint}")));
        }

        self.step(&work.id, JobState::Verifying, None).await?;
        let now = self.discs.check(&work.disc).await;
        if now.map_err(|error| failed(error.to_string()))? != work.film {
            return Err(failed("Another disc took its place."));
        }
        let mode = work.details.mode;
        let name = format!("{}.mkv", work.details.folder);
        blocking(move || {
            check(&copy, mode, &name)?;
            fs::write(staging.join(CHECKED), "")?;
            Ok(())
        })
        .await?
    }

    /// Puts a checked copy in its place and adds it to the library. Does the same again after a stop
    /// halfway, without a second copy.
    async fn publish(&self, id: &Id, details: &Details) -> Result<(), Stopped> {
        self.step(id, JobState::Publishing, Some(100)).await?;
        let gone = || failed("The folder for it is not connected.");
        let root = self.root(&details.root).ok_or_else(gone)?;
        let staging = staging(&root, id);
        let target = root.path.join(&details.folder);
        let source = staging.join(FILM);
        if !staging.join(CHECKED).is_file() {
            return Err(failed("The copy is gone."));
        }
        if source.exists() {
            if target.exists() {
                return Err(failed(format!(
                    "A folder called {} appeared meanwhile. The copy is in {}.",
                    details.folder,
                    source.display()
                )));
            }
            fs::rename(&source, &target)?;
        }
        let film = film_in(&root.path, &details.folder);
        let mut film = film.ok_or_else(|| failed("The saved film can't be found."))?;
        film.external_id = root.external_id(&film);
        let mut library = self.library.lock().await;
        library.complete_job(id, &root.name, &film).await?;
        drop(library);
        // An empty folder in a hidden place harms nobody.
        let _ = remove(&staging);
        Ok(())
    }
}

struct Work {
    id: Id,
    disc: Id,
    film: FilmDisc,
    tool: MakeMkv,
    root: Root,
    details: Details,
}

fn view(job: &Job) -> Result<JobView, LibraryError> {
    let details = Details::of(job)?;
    Ok(JobView {
        id: job.id.clone(),
        title: details.title,
        drive: details.drive,
        state: job.state,
        percent: job.percent,
        reason: job.error.clone(),
    })
}

fn staging(root: &Root, job: &Id) -> PathBuf {
    root.path.join(STAGING).join(job.as_str())
}

/// Checks that MakeMKV really left a film, and gives a single file a good name.
fn check(copy: &Path, mode: BackupMode, name: &str) -> Result<(), Stopped> {
    if mode == BackupMode::Disc && is_disc(copy) {
        return Ok(());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(copy)? {
        files.push(entry?.path());
    }
    let wanted = match mode {
        BackupMode::Disc => "iso",
        BackupMode::Film => "mkv",
    };
    let [file] = files.as_slice() else {
        return Err(failed("MakeMKV did not leave the film where it should be."));
    };
    let mut start = [0; 4];
    const VIDEO: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
    let is_right = file.extension().is_some_and(|ending| ending == wanted)
        && fs::File::open(file)?.read_exact(&mut start).is_ok()
        && (mode == BackupMode::Disc || start == VIDEO);
    if !is_right {
        return Err(failed("The saved film can't be read."));
    }
    if mode == BackupMode::Film {
        fs::rename(file, copy.join(name))?;
    }
    Ok(())
}

/// A folder name that every system allows and that is not in use.
fn free_name(root: &Path, title: &str, taken: &[String]) -> String {
    let plain: String = title
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            character if character.is_control() => ' ',
            character => character,
        })
        .collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    let plain: String = words.join(" ").chars().take(100).collect();
    let plain = plain.trim_matches(['.', ' ']);
    // Windows opens a device for some short names, and never for one with a word behind it.
    let plain = match plain {
        "" => "Untitled disc".to_owned(),
        short if short.len() <= 4 => format!("{short} (film)"),
        long => long.to_owned(),
    };
    let numbered = (2..).map(|number| format!("{plain} ({number})"));
    std::iter::once(plain.clone())
        .chain(numbered)
        .find(|name| !taken.contains(name) && !root.join(name).exists())
        .unwrap_or(plain)
}

fn size(folder: &Path) -> u64 {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.metadata() {
            Ok(data) if data.is_dir() => size(&entry.path()),
            Ok(data) => data.len(),
            Err(_) => 0,
        })
        .sum()
}

fn remove(folder: &Path) -> Result<(), LibraryError> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as Shared;
    use std::time::Duration;

    use desktop::{Disc, DiscDrive};
    use library::Filter;
    use serde_json::json;

    use super::*;
    use crate::cartridges::Drives;
    use crate::pictures::PictureFinder;
    use crate::roots::look_for_games;

    struct Room {
        folder: PathBuf,
        inside: Arc<Shared<PathBuf>>,
        library: Arc<Mutex<Library>>,
        discs: Arc<Discs>,
        backups: Arc<Backups>,
        profile: Id,
    }

    impl Room {
        async fn new(name: &str) -> Self {
            let folder = std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .join(format!("shelf-play-{name}-{}", std::process::id()));
            let data = folder.join("data");
            for (disc, text) in [("harbor", "one"), ("pier", "two")] {
                let menu = folder.join(disc).join("BDMV");
                fs::create_dir_all(menu.join("PLAYLIST")).unwrap();
                fs::write(menu.join("index.bdmv"), text).unwrap();
            }
            fs::create_dir_all(&data).unwrap();
            fs::create_dir_all(folder.join("films")).unwrap();
            let write = |name: &str, text: serde_json::Value| {
                fs::write(data.join(name), text.to_string()).unwrap();
            };
            let films = folder.join("films");
            write(
                "roots.json",
                json!([{"name": "films", "path": films, "contents": "movies"}]),
            );
            // This test program plays MakeMKV, see `tool`.
            write(
                "backup.json",
                json!({"program": std::env::current_exe().unwrap(), "arguments":
                ["--exact", "backups::tests::tool", "--ignored", "--nocapture", "--"]}),
            );

            let mut library = Library::open(&data).await.unwrap();
            let profile = library.first_profile().await.unwrap();
            let library = Arc::new(Mutex::new(library));
            let inside = Arc::new(Shared::new(folder.join("harbor")));
            let drives = Drives::new(Vec::new).with_discs({
                let inside = inside.clone();
                move |_| {
                    let path = inside.lock().unwrap().clone();
                    vec![DiscDrive {
                        device: "E:".into(),
                        disc: Some(Disc {
                            path,
                            label: "HARBOR_LIGHTS".into(),
                        }),
                    }]
                }
            });
            let discs = Arc::new(Discs::new(drives));
            discs.look(&library, false).await.unwrap();
            Self {
                backups: Arc::new(Backups::new(
                    &data,
                    library.clone(),
                    discs.clone(),
                    Arc::new(Log::open(&data)),
                )),
                folder,
                inside,
                library,
                discs,
                profile,
            }
        }

        /// What the pretended MakeMKV does with the next disc.
        fn mood(&self, mood: &str) {
            fs::write(self.folder.join("mood"), mood).unwrap();
        }

        async fn start(&self, key: &str, mode: BackupMode) -> Result<JobView, BackupError> {
            let disc_id = self.discs.view(&self.library).await.unwrap().remove(0).id;
            let asked = StartBackup {
                disc_id,
                mode,
                destination: "films".into(),
            };
            self.backups.start(&self.profile, key, &asked).await
        }

        async fn until(&self, id: &Id, ready: impl Fn(&JobView) -> bool) -> JobView {
            loop {
                let jobs = self.backups.jobs().await.unwrap();
                let job = jobs.into_iter().find(|job| job.id == *id).unwrap();
                if ready(&job) {
                    return job;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }

        async fn end(&self, id: &Id) -> JobView {
            self.until(id, |job| !job.state.is_active()).await
        }

        async fn shelf(&self) -> Vec<String> {
            let mut library = self.library.lock().await;
            let page = library.browse(&Filter::default(), None, 100).await;
            page.unwrap()
                .cards
                .into_iter()
                .map(|card| card.title)
                .collect()
        }

        /// Looks through the folder with films, as happens every ten minutes.
        async fn scan(&self) {
            let root = self.backups.root("films").unwrap();
            let mut pictures = PictureFinder::default();
            let done = look_for_games(&self.library, root, &mut pictures);
            done.await.unwrap();
        }

        fn leave(self) {
            let folder = self.folder.clone();
            drop(self);
            // The last job may still be letting go of the library.
            for _ in 0..100 {
                if fs::remove_dir_all(&folder).is_ok() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    /// Plays `makemkvcon`: a drive with one disc that has a trailer and a film.
    #[test]
    #[ignore = "the tests below start it"]
    fn tool() {
        let arguments: Vec<String> = std::env::args().skip_while(|text| text != "--").collect();
        let has = |text: &str| arguments.iter().any(|argument| argument == text);
        assert!(has("-r"));
        println!("MSG:1005,0,1,\"MakeMKV started\",\"%1 started\",\"MakeMKV\"");
        if has("info") {
            if has(NO_DISC) {
                println!("DRV:0,0,999,0,\"Empty\",\"\",\"D:\"");
                println!("DRV:1,2,999,12,\"BD-RE\",\"HARBOR_LIGHTS\",\"E:\"");
            } else {
                assert!(has("disc:1"));
                println!("TINFO:0,9,0,\"0:12:00\"\nTINFO:1,9,0,\"1:52:13\"");
            }
            return;
        }
        let folder = PathBuf::from(arguments.last().unwrap());
        let mood = fs::read_to_string(folder.join("../../../../mood")).unwrap_or_default();
        println!("PRGV:100,16384,65536");
        fs::write(folder.join("title_t01.mkv"), [0x1A, 0x45, 0xDF, 0xA3, 1, 2]).unwrap();
        match mood.as_str() {
            "slow" => std::thread::sleep(Duration::from_secs(30)),
            "scratched" => {
                println!("MSG:5010,0,0,\"The disc is scratched.\",\"The disc is scratched.\"");
                panic!("this is what the tests want");
            }
            "careless" => {
                fs::remove_file(folder.join("title_t01.mkv")).unwrap();
                return;
            }
            _ => {}
        }
        if has("backup") {
            fs::remove_file(folder.join("title_t01.mkv")).unwrap();
            fs::create_dir_all(folder.join("BDMV")).unwrap();
            fs::write(folder.join("BDMV/index.bdmv"), "one").unwrap();
        } else {
            assert!(has("mkv") && has("disc:1") && has("1"));
        }
        println!("PRGV:65536,65536,65536");
    }

    const NO_DISC: &str = "disc:9999";

    #[tokio::test]
    async fn a_disc_is_saved_once_as_a_film_or_as_a_whole() {
        let room = Room::new("save").await;
        let disc = room.discs.view(&room.library).await.unwrap().remove(0).id;
        let plan = room.backups.plan(&disc).await.unwrap();
        assert_eq!((plan.title.as_str(), plan.bytes), ("Harbor Lights", 3));
        assert_eq!(plan.destinations[0].name, "films");
        assert!(plan.destinations[0].free_bytes.is_some());

        let job = room.start("a", BackupMode::Film).await.unwrap();
        // The same press, sent again.
        assert_eq!(room.start("a", BackupMode::Film).await.unwrap().id, job.id);
        let done = room.end(&job.id).await;
        assert_eq!((done.state, done.reason), (JobState::Completed, None));
        let films = room.folder.join("films");
        assert!(films.join("Harbor Lights/Harbor Lights.mkv").is_file());
        assert!(!films.join(STAGING).join(job.id.as_str()).exists());
        assert_eq!(room.shelf().await, ["Harbor Lights"]);
        room.scan().await;
        assert_eq!(
            room.shelf().await,
            ["Harbor Lights"],
            "a scan finds the same film"
        );

        // A name that is taken is never written over.
        let whole = room.start("b", BackupMode::Disc).await.unwrap();
        assert_eq!(room.end(&whole.id).await.state, JobState::Completed);
        assert!(is_disc(&films.join("Harbor Lights (2)")));
        assert!(films.join("Harbor Lights/Harbor Lights.mkv").is_file());
        room.leave();
    }

    /// EC-6
    #[tokio::test]
    async fn a_copy_that_goes_wrong_never_becomes_a_film() {
        let room = Room::new("wrong").await;
        room.mood("slow");
        let slow = room.start("a", BackupMode::Film).await.unwrap();
        room.until(&slow.id, |job| job.percent == Some(25)).await;
        let second = room.start("b", BackupMode::Film).await;
        assert!(matches!(second, Err(BackupError::InUse)));
        assert!(room.backups.is_using("E:").await.unwrap());
        room.scan().await;
        assert_eq!(
            room.shelf().await.len(),
            0,
            "a scan does not see half a film"
        );
        room.backups.cancel(&slow.id).await.unwrap();
        assert_eq!(room.end(&slow.id).await.state, JobState::Cancelled);
        assert!(!room.backups.is_using("E:").await.unwrap());

        room.mood("scratched");
        let bad = room.start("c", BackupMode::Film).await.unwrap();
        let ended = room.end(&bad.id).await;
        assert_eq!(ended.state, JobState::Failed);
        let reason = ended.reason.unwrap();
        assert_eq!(reason, "MakeMKV says: The disc is scratched.");
        let left = room
            .folder
            .join("films")
            .join(STAGING)
            .join(bad.id.as_str());
        assert!(left.exists(), "the owner may want to look at it");
        room.backups.clear(&bad.id).await.unwrap();
        assert!(!left.exists());

        room.mood("careless");
        let empty = room.start("d", BackupMode::Film).await.unwrap();
        assert_eq!(room.end(&empty.id).await.state, JobState::Failed);

        // Another disc takes the place of this one while it is being saved.
        room.mood("");
        let swapped = room.start("e", BackupMode::Film).await.unwrap();
        *room.inside.lock().unwrap() = room.folder.join("pier");
        room.discs.look(&room.library, false).await.unwrap();
        assert_eq!(room.end(&swapped.id).await.state, JobState::Failed);
        assert_eq!(room.shelf().await.len(), 0);
        room.leave();
    }

    /// AC-6
    #[tokio::test]
    async fn a_stop_at_any_moment_leaves_one_film_or_none() {
        let room = Room::new("stop").await;
        let films = room.folder.join("films");
        for (index, (state, moved)) in [
            (JobState::Running, false),
            (JobState::Publishing, false),
            (JobState::Publishing, true),
        ]
        .into_iter()
        .enumerate()
        {
            let folder = format!("Harbor Lights {index}");
            let details = json!({"title": "Harbor Lights", "drive": "E:", "mode": "film",
                "root": "films", "folder": folder});
            let mut library = room.library.lock().await;
            let key = index.to_string();
            let added = library.add_job(&room.profile, &key, KIND, &details).await;
            let id = added.unwrap().0.id;
            library.set_job(&id, state, None, None).await.unwrap();
            drop(library);
            let staging = films.join(STAGING).join(id.as_str());
            fs::create_dir_all(&staging).unwrap();
            fs::write(staging.join(CHECKED), "").unwrap();
            let copy = if moved {
                films.join(&folder)
            } else {
                staging.join(FILM)
            };
            fs::create_dir_all(&copy).unwrap();
            fs::write(copy.join(format!("{folder}.mkv")), "a film").unwrap();

            // It stops again right after it started, and once more.
            room.backups.recover().await.unwrap();
            room.backups.recover().await.unwrap();
            let expected = match state {
                JobState::Running => JobState::Interrupted,
                _ => JobState::Completed,
            };
            assert_eq!(room.end(&id).await.state, expected);
            room.scan().await;
            let mut shelf = room.shelf().await;
            shelf.retain(|title| *title == folder);
            assert_eq!(shelf.len(), usize::from(state == JobState::Publishing));
            assert_eq!(films.join(&folder).is_dir(), state == JobState::Publishing);
        }
        room.leave();
    }

    #[test]
    fn folder_names_work_on_every_system() {
        let root = std::env::temp_dir();
        let name = |title| free_name(&root, title, &[]);
        assert_eq!(name("Pier: The \"Return\"?"), "Pier The Return");
        assert_eq!(name("../../etc"), "etc (film)");
        assert_eq!(name("con"), "con (film)");
        assert_eq!(name("..."), "Untitled disc");
        assert_eq!(
            free_name(&root, "A long one", &["A long one".into()]),
            "A long one (2)"
        );
    }
}
