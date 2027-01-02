//! Discs with copy protection. Our system doesn't come with what opens them, because not every country allows
//! that. Once the owner turns it on, `system/files/usr/libexec/media-center/discs` gets it from the people who
//! make it, and the film player finds it in a folder next to the library.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use contracts::{DiscKind, ProtectedDiscs, ProtectedState};

use crate::log::Log;

/// Starts MakeMKV for the film player.
const MAKEMKV: &str = "/usr/libexec/media-center/makemkvcon";
const KINDS: [DiscKind; 2] = [DiscKind::Dvd, DiscKind::Bluray];
/// The owner may be watching something right after the start.
const SETTLED: Duration = Duration::from_secs(10 * 60);
const LOOK_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
const SECTOR: usize = 2048;
/// Half a megabyte is enough to meet a protected part, and quick to read.
const SECTORS: usize = 256;
/// Where a sector says that it is scrambled.
const SCRAMBLED: (usize, u8) = (0x14, 0x30);

fn name(kind: DiscKind) -> &'static str {
    match kind {
        DiscKind::Dvd => "dvd",
        DiscKind::Bluray => "bluray",
    }
}

/// It stays when the system is updated, and it isn't copied with the library.
fn folder(data: &Path, kind: DiscKind) -> PathBuf {
    data.with_file_name("disc-tools").join(name(kind))
}

fn libraries(data: &Path, kind: DiscKind) -> PathBuf {
    folder(data, kind).join("lib")
}

fn is_on(data: &Path, kind: DiscKind) -> bool {
    libraries(data, kind).is_dir()
}

/// What the film player needs in its environment to find everything that the owner turned on.
pub fn environment(data: &Path) -> Vec<(&'static str, OsString)> {
    let mut places: Vec<PathBuf> = KINDS
        .into_iter()
        .filter(|kind| is_on(data, *kind))
        .map(|kind| libraries(data, kind))
        .collect();
    if places.is_empty() {
        return Vec::new();
    }
    if let Some(before) = std::env::var_os("LD_LIBRARY_PATH") {
        places.extend(std::env::split_paths(&before));
    }
    let Ok(places) = std::env::join_paths(places) else {
        return Vec::new();
    };
    let mut all = vec![("LD_LIBRARY_PATH", places)];
    if is_on(data, DiscKind::Bluray) {
        // libbluray would look for another library first, which has no keys.
        all.extend(["LIBAACS_PATH", "LIBBDPLUS_PATH"].map(|name| (name, "libmmbd".into())));
        all.push(("MAKEMKVCON", MAKEMKV.into()));
    }
    all
}

/// Whether the owner let MakeMKV in, which also saves discs.
pub fn has_makemkv(data: &Path) -> bool {
    is_on(data, DiscKind::Bluray)
}

/// Whether the player would only show an error, because the owner didn't turn this kind on.
pub fn is_locked(data: &Path, kind: DiscKind, disc: &Path) -> bool {
    !is_on(data, kind)
        && match kind {
            DiscKind::Dvd => has_scrambled_film(disc),
            DiscKind::Bluray => disc.join("AACS/Unit_Key_RO.inf").is_file(),
        }
}

/// Looks into the largest part of a DVD. A drive doesn't even read protected sectors to somebody without a key.
fn has_scrambled_film(disc: &Path) -> bool {
    let files = fs::read_dir(disc.join("VIDEO_TS"));
    let films = files.into_iter().flatten().flatten().filter(|file| {
        let name = file.file_name().to_string_lossy().to_uppercase();
        name.ends_with(".VOB")
    });
    let largest = films.max_by_key(|file| file.metadata().map_or(0, |about| about.len()));
    let Some(mut film) = largest.and_then(|file| File::open(file.path()).ok()) else {
        return false;
    };
    let mut sector = [0; SECTOR];
    for _ in 0..SECTORS {
        match film.read_exact(&mut sector) {
            Ok(()) if sector[SCRAMBLED.0] & SCRAMBLED.1 != 0 => return true,
            Ok(()) => {}
            Err(error) => return error.kind() != ErrorKind::UnexpectedEof,
        }
    }
    false
}

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Getting,
    Failed,
}

/// Turns it on and off, and keeps what was fetched fresh.
pub struct Protected {
    data: PathBuf,
    /// The program that gets everything, with its first arguments.
    tool: Vec<OsString>,
    now: Mutex<HashMap<DiscKind, Doing>>,
    log: Arc<Log>,
}

impl Protected {
    pub fn new(data: &Path, tool: Vec<OsString>, log: Arc<Log>) -> Self {
        Self {
            data: data.into(),
            tool,
            now: Mutex::default(),
            log,
        }
    }

    fn now(&self) -> MutexGuard<'_, HashMap<DiscKind, Doing>> {
        self.now.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn view(&self) -> ProtectedDiscs {
        let now = self.now();
        let state = |kind| match now.get(&kind) {
            // It gets a newer one.
            _ if is_on(&self.data, kind) => ProtectedState::On,
            Some(Doing::Getting) => ProtectedState::Getting,
            Some(Doing::Failed) => ProtectedState::Failed,
            None => ProtectedState::Off,
        };
        ProtectedDiscs {
            dvd: state(DiscKind::Dvd),
            bluray: state(DiscKind::Bluray),
        }
    }

    /// Takes as long as the download does.
    pub fn get(&self, kind: DiscKind) {
        if self.now().insert(kind, Doing::Getting) == Some(Doing::Getting) {
            return;
        }
        let result = self.run("get", kind);
        let mut now = self.now();
        match result {
            Ok(()) => drop(now.remove(&kind)),
            Err(error) => {
                self.log.problem("what opens protected discs", &error);
                now.insert(kind, Doing::Failed);
            }
        }
    }

    /// Fails with `ResourceBusy` while it is being fetched.
    pub fn forget(&self, kind: DiscKind) -> Result<()> {
        if self.now().get(&kind) == Some(&Doing::Getting) {
            return Err(ErrorKind::ResourceBusy.into());
        }
        self.run("forget", kind)?;
        self.now().remove(&kind);
        Ok(())
    }

    fn run(&self, what: &str, kind: DiscKind) -> Result<()> {
        let (program, first) = self.tool.split_first().ok_or(ErrorKind::NotFound)?;
        let mut command = Command::new(program);
        command.args(first).args([what, name(kind)]);
        command.arg(folder(&self.data, kind)).stdin(Stdio::null());
        // What it says ends up in the journal of the system.
        if command.status()?.success() {
            Ok(())
        } else {
            Err(std::io::Error::other("it could not be fetched or removed"))
        }
    }

    /// Discs that come out later can need a newer version.
    pub async fn keep_fresh(self: Arc<Self>) {
        tokio::time::sleep(SETTLED).await;
        loop {
            for kind in KINDS {
                let this = self.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if is_on(&this.data, kind) {
                        this.get(kind);
                    }
                })
                .await;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn room(name: &str) -> PathBuf {
        let room = std::env::temp_dir().join(format!("protected-{name}-{}", std::process::id()));
        fs::create_dir_all(room.join("library")).unwrap();
        room
    }

    #[test]
    fn it_notices_which_discs_are_protected() {
        let room = room("discs");
        let (data, disc) = (room.join("library"), room.join("disc"));
        fs::create_dir_all(disc.join("VIDEO_TS")).unwrap();
        let film = disc.join("VIDEO_TS/VTS_01_1.VOB");
        let mut sectors = vec![0; 20 * SECTOR];
        fs::write(&film, &sectors).unwrap();
        fs::write(disc.join("VIDEO_TS/VIDEO_TS.VOB"), [0xff; SECTOR]).unwrap();
        assert!(!is_locked(&data, DiscKind::Dvd, &disc));
        sectors[12 * SECTOR + SCRAMBLED.0] = 0x10;
        fs::write(&film, &sectors).unwrap();
        assert!(is_locked(&data, DiscKind::Dvd, &disc));
        assert_eq!(environment(&data), []);
        fs::create_dir_all(libraries(&data, DiscKind::Dvd)).unwrap();
        assert!(!is_locked(&data, DiscKind::Dvd, &disc));
        let (name, places) = environment(&data).remove(0);
        assert_eq!(name, "LD_LIBRARY_PATH");
        let first = std::env::split_paths(&places).next();
        assert_eq!(first, Some(room.join("disc-tools/dvd/lib")));

        assert!(!is_locked(&data, DiscKind::Bluray, &disc));
        fs::create_dir_all(disc.join("AACS")).unwrap();
        fs::write(disc.join("AACS/Unit_Key_RO.inf"), "").unwrap();
        assert!(is_locked(&data, DiscKind::Bluray, &disc));
        assert_eq!(environment(&data).len(), 1);
        fs::create_dir_all(libraries(&data, DiscKind::Bluray)).unwrap();
        assert!(!is_locked(&data, DiscKind::Bluray, &disc));
        let names = environment(&data).into_iter().map(|(name, _)| name);
        let expected = [
            "LD_LIBRARY_PATH",
            "LIBAACS_PATH",
            "LIBBDPLUS_PATH",
            "MAKEMKVCON",
        ];
        assert!(names.eq(expected));
        fs::remove_dir_all(room).unwrap();
    }

    #[test]
    fn the_owner_turns_it_on_and_off() {
        let room = room("tool");
        let data = room.join("library");
        let script =
            "case $0 in get) [ -e \"$2/../ok\" ] && mkdir -p \"$2/lib\";; *) rm -r \"$2\";; esac";
        let tool = ["sh", "-c", script].map(OsString::from).into();
        let protected = Protected::new(&data, tool, Arc::new(Log::open(&data)));
        let dvd = || protected.view().dvd;
        assert_eq!(dvd(), ProtectedState::Off);
        protected.get(DiscKind::Dvd);
        assert_eq!(dvd(), ProtectedState::Failed);
        fs::create_dir_all(room.join("disc-tools/dvd")).unwrap();
        fs::write(room.join("disc-tools/ok"), "").unwrap();
        protected.get(DiscKind::Dvd);
        assert_eq!(dvd(), ProtectedState::On);
        assert_eq!(protected.view().bluray, ProtectedState::Off);
        protected.forget(DiscKind::Dvd).unwrap();
        assert_eq!(dvd(), ProtectedState::Off);
        fs::remove_dir_all(room).unwrap();
    }
}
