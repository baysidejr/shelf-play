//! Installs a finished build for one user, next to the version before, and goes back to that one.
//!
//! Every version keeps a folder of its own, so a copy that fails halfway never touches the one in
//! use. The library is copied before a newer version may change it.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use library::LibraryError;
use media_core::Failure;
use serde::{Deserialize, Serialize};

mod shortcuts;

pub use shortcuts::{Shortcuts, Start, System};

/// How long a service gets to close its library.
const CLOSING: Duration = Duration::from_secs(15);
/// These have to be in the folder of a finished build.
const PARTS: [&str; 3] = ["media-center", "media-core", "media-center-setup"];

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("This folder holds no complete Media Center. Unpack the whole zip file first.")]
    Incomplete,
    #[error("Media Center is still open. Close it, and run this again.")]
    StillOpen,
    #[error("There is no version before this one.")]
    NothingBefore,
    #[error("Media Center is not installed for this user.")]
    NotInstalled,
    #[error("The library was changed by a newer version, and there is no copy from before that.")]
    NoCopy,
    #[error("The copy of {0} is damaged. Run this again.")]
    Damaged(String),
    #[error("The start menu could not be updated: {0}. Restart this computer, and run this again.")]
    Shortcuts(std::io::Error),
    #[error("{0}")]
    Service(Failure),
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, SetupError>;

/// One version of the programs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    /// Also the name of its folder.
    pub name: String,
    /// The newest library that it can open.
    pub library: usize,
}

impl Version {
    /// The version that this program belongs to.
    pub fn this() -> Self {
        let build = option_env!("MEDIA_CENTER_BUILD").unwrap_or("dev");
        Self {
            name: format!("{}-{build}", env!("CARGO_PKG_VERSION")),
            library: library::VERSION,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Installed {
    current: Version,
    before: Option<Before>,
    at_sign_in: bool,
    /// Older versions did not write this.
    #[serde(default)]
    tv_at_sign_in: bool,
}

impl Installed {
    fn names(&self, version: &Version) -> bool {
        let before = self.before.as_ref().map(|before| &before.version);
        self.current.name == version.name || before.is_some_and(|one| one.name == version.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Before {
    version: Version,
    /// The library as that version left it.
    copy: Option<PathBuf>,
}

/// Where everything goes.
pub struct Setup<S> {
    pub programs: PathBuf,
    pub data: PathBuf,
    pub shortcuts: S,
}

impl<S: Shortcuts> Setup<S> {
    /// Installs the build in `from`, or upgrades to it. Running it again repairs the shortcuts.
    pub async fn install(&self, from: &Path, version: &Version) -> Result<PathBuf> {
        for part in PARTS {
            if !from.join(program(part)).is_file() {
                return Err(SetupError::Incomplete);
            }
        }
        let known = self.installed()?;
        let folder = self.folder(version);
        // Any other folder may be what is left of one that was being removed.
        let is_whole = known.as_ref().is_some_and(|known| known.names(version)) && folder.exists();
        if !is_whole {
            let draft = self.programs.join("versions/unfinished");
            remove(&draft)?;
            copy_folder(from, &draft)?;
            remove(&folder)?;
            fs::rename(&draft, &folder)?;
        }
        let state = match known {
            Some(known) if known.current == *version => known,
            Some(known) => {
                self.stop().await?;
                Installed {
                    before: Some(Before {
                        version: known.current.clone(),
                        copy: library::copy_before_upgrade(&self.data).await?,
                    }),
                    current: version.clone(),
                    ..known
                }
            }
            None => Installed {
                current: version.clone(),
                before: None,
                at_sign_in: false,
                tv_at_sign_in: false,
            },
        };
        self.use_version(&state)?;
        self.clean_up(&state);
        Ok(folder)
    }

    /// Goes back to the version before. A library that the newer one changed goes back with it.
    pub async fn go_back(&self) -> Result<PathBuf> {
        let known = self.installed()?.ok_or(SetupError::NotInstalled)?;
        let before = known.before.clone().ok_or(SetupError::NothingBefore)?;
        let folder = self.folder(&before.version);
        if !folder.is_dir() {
            return Err(SetupError::NothingBefore);
        }
        self.stop().await?;
        let now = library::version_of(&self.data).await?;
        if now.is_some_and(|now| now > before.version.library) {
            // Only the older version knows how its library looks.
            let copy = before.copy.ok_or(SetupError::NoCopy)?;
            let result = std::process::Command::new(folder.join(program("media-center-setup")))
                .arg("--data")
                .arg(&self.data)
                .arg("--restore")
                .arg(copy)
                .status()?;
            if !result.success() {
                return Err(SetupError::NoCopy);
            }
        }
        self.use_version(&Installed {
            current: before.version,
            before: None,
            ..known
        })?;
        Ok(folder)
    }

    /// Whether the background service starts with the computer. Without it, the TV app doesn't either.
    pub fn at_sign_in(&self, on: bool) -> Result<()> {
        let mut known = self.installed()?.ok_or(SetupError::NotInstalled)?;
        known.at_sign_in = on;
        known.tv_at_sign_in &= on;
        self.use_version(&known)
    }

    /// Whether the TV app opens with the computer. Turning that off leaves the service as it was.
    pub fn tv_at_sign_in(&self, on: bool) -> Result<()> {
        let mut known = self.installed()?.ok_or(SetupError::NotInstalled)?;
        known.tv_at_sign_in = on;
        self.use_version(&known)
    }

    /// Takes the programs away. The library, themes and settings stay.
    pub async fn remove(&self) -> Result<()> {
        self.installed()?.ok_or(SetupError::NotInstalled)?;
        self.stop().await?;
        self.shortcuts.clear().map_err(SetupError::Shortcuts)?;
        fs::remove_file(self.programs.join("installed.json"))?;
        // On Windows the program that runs now stays until somebody deletes the folder.
        let _ = remove(&self.programs.join("versions"));
        Ok(())
    }

    fn folder(&self, version: &Version) -> PathBuf {
        self.programs.join("versions").join(&version.name)
    }

    fn installed(&self) -> Result<Option<Installed>> {
        match fs::read(self.programs.join("installed.json")) {
            Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn use_version(&self, state: &Installed) -> Result<()> {
        let folder = self.folder(&state.current);
        let draft = self.programs.join("installed.tmp");
        fs::write(&draft, serde_json::to_vec_pretty(state)?)?;
        fs::rename(draft, self.programs.join("installed.json"))?;
        media_core::tell_tv_app(&self.data, &folder.join(program("media-center")))?;
        let service = folder.join(program("media-core"));
        let start = (state.at_sign_in || state.tv_at_sign_in).then_some(Start {
            service: &service,
            opens_tv: state.tv_at_sign_in,
        });
        self.shortcuts
            .point_to(&folder.join(program("media-center")), start)
            .map_err(SetupError::Shortcuts)
    }

    /// Keeps only what `installed.json` names. What Windows still uses goes next time.
    fn clean_up(&self, state: &Installed) {
        let kept = [
            Some(&state.current.name),
            state.before.as_ref().map(|before| &before.version.name),
        ];
        let folders = fs::read_dir(self.programs.join("versions"));
        for folder in folders.into_iter().flatten().flatten() {
            let name = folder.file_name();
            if !kept.iter().flatten().any(|kept| name == kept.as_str()) {
                let _ = remove(&folder.path());
            }
        }
    }

    async fn stop(&self) -> Result<()> {
        let asked = media_core::ask_to_quit(&self.data).await;
        if !asked.map_err(SetupError::Service)? {
            return Ok(());
        }
        let deadline = tokio::time::Instant::now() + CLOSING;
        while media_core::is_running(&self.data)? {
            if tokio::time::Instant::now() > deadline {
                return Err(SetupError::StillOpen);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(())
    }
}

/// For programs that come with the system. When the owner went back to an older system, the library can
/// be too new for it, and goes back to the copy from before the upgrade. Says whether it did.
pub async fn fit_library(data: &Path) -> Result<bool> {
    let now = library::version_of(data).await?;
    if now.is_none_or(|now| now <= library::VERSION) {
        return Ok(false);
    }
    let copy = library::copy_for_this_version(data)?.ok_or(SetupError::NoCopy)?;
    library::Library::restore(data, &copy).await?;
    Ok(true)
}

fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn remove(folder: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Copies files and folders, and reads each file back.
fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_folder(&source, &target)?;
        } else if kind.is_file() {
            fs::copy(&source, &target)?;
            let digest = |file: &Path| packaging::digest(File::open(file)?);
            if digest(&source)? != digest(&target)? {
                let name = entry.file_name().to_string_lossy().into_owned();
                return Err(SetupError::Damaged(name));
            }
        }
    }
    Ok(())
}
