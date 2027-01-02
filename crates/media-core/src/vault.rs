//! Keeps the owner's keys and sign-ins encrypted on the disk. `systemd-creds` does that, with a key that only the
//! system can read and, where the computer has one, its security chip. So the files are worth nothing in
//! another computer. Nobody types a password here, so a program of the same account can still ask for them.
//!
//! Programs such as gogdl want a file of their own. They get one in memory, and what they write there is
//! encrypted again. Without `systemd-creds` the files stay as they were, for the owner's eyes only.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::log::Log;

/// A security chip can take its time, above all when several ask.
const LIMIT: Duration = Duration::from_secs(30);
/// A program is done with a file that stays the same for this long.
const CALM: Duration = Duration::from_secs(2);

/// What encrypts, and where there is room in memory. The default encrypts nothing, for tests.
#[derive(Clone, Debug, Default)]
pub struct Lock {
    /// `systemd-creds` with its first arguments.
    pub program: Option<Vec<OsString>>,
    /// A folder that is gone when the computer is off.
    pub memory: Option<PathBuf>,
}

impl Lock {
    pub fn usual() -> Self {
        let memory = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
        Self {
            program: cfg!(target_os = "linux").then(|| vec!["systemd-creds".into()]),
            memory: memory.filter(|folder| folder.is_absolute()),
        }
    }
}

/// How a file looked: when it changed, and its size.
type Look = Option<(SystemTime, u64)>;

struct Lent {
    /// What is encrypted on the disk.
    kept: Option<[u8; 32]>,
    last: Look,
    /// The look of the file whose content was encrypted last.
    done: Look,
}

pub struct Vault {
    folder: PathBuf,
    /// The program, and the folder in memory. `None` when this computer can't encrypt.
    lock: Option<(Vec<OsString>, PathBuf)>,
    lent: Mutex<HashMap<&'static str, Lent>>,
    log: Arc<Log>,
}

impl Vault {
    pub fn open(data: &Path, lock: Lock, log: Arc<Log>) -> Self {
        let folder = data.join("locked");
        // Two libraries must not share a place.
        let place = Sha256::digest(data.as_os_str().as_encoded_bytes());
        let place: String = place[..8].iter().map(|one| format!("{one:02x}")).collect();
        let memory = lock
            .memory
            .map(|memory| memory.join(format!("media-center-{place}")));
        let mut vault = Self {
            folder,
            lock: lock.program.zip(memory),
            lent: Mutex::default(),
            log,
        };
        // A computer that did it before can do it, and its files must not count as missing.
        if vault.lock.is_some()
            && !vault.has_any()
            && let Err(error) = vault.try_out()
        {
            vault.log.problem("locking keys and sign-ins", &error);
            vault.lock = None;
        }
        vault
    }

    pub fn is_on(&self) -> bool {
        self.lock.is_some()
    }

    fn has_any(&self) -> bool {
        fs::read_dir(&self.folder).is_ok_and(|files| files.flatten().next().is_some())
    }

    fn try_out(&self) -> Result<()> {
        let sample = b"sample";
        match self.run("decrypt", "sample", &self.run("encrypt", "sample", sample)?)? {
            same if same == sample => Ok(()),
            _ => Err(Error::other("what came back is not the same")),
        }
    }

    /// The secret goes through pipes, as others can see the arguments of a program.
    fn run(&self, verb: &str, name: &str, input: &[u8]) -> Result<Vec<u8>> {
        let (program, _) = self.lock.as_ref().ok_or(ErrorKind::Unsupported)?;
        let (program, first) = program.split_first().ok_or(ErrorKind::NotFound)?;
        let mut command = Command::new(program);
        command
            .args(first)
            .args([verb, "--user", "--no-ask-password"]);
        command.args([&format!("--name=media-center.{name}"), "-", "-"]);
        let output = desktop::output_of(&mut command, input, LIMIT)?;
        if !output.status.success() {
            let why = String::from_utf8_lossy(&output.stderr);
            let why = why.lines().last().unwrap_or("it gave no reason");
            return Err(Error::other(format!("systemd-creds can't {verb}: {why}")));
        }
        Ok(output.stdout)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.cred"))
    }

    /// `None` when there is nothing. What a new security chip can't open any more counts as nothing, and
    /// stays there under another name. An error means that the lock doesn't work at the moment.
    pub fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let file = self.file(name);
        let locked = match fs::read(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            locked => locked?,
        };
        let open = || self.run("decrypt", name, &locked);
        if let Ok(secret) = open() {
            return Ok(Some(secret));
        }
        self.try_out()?;
        match open() {
            Ok(secret) => Ok(Some(secret)),
            Err(error) => {
                self.log.problem("a lock that no longer opens", &error);
                fs::rename(&file, file.with_extension("old"))?;
                Ok(None)
            }
        }
    }

    /// Replaces what was there, once it is sure that the new one can be opened again.
    pub fn keep(&self, name: &str, secret: &[u8]) -> Result<()> {
        let locked = self.run("encrypt", name, secret)?;
        if self.run("decrypt", name, &locked)? != secret {
            return Err(Error::other("what came back is not the same"));
        }
        fs::create_dir_all(&self.folder)?;
        let file = self.file(name);
        loopback::write_private(&file, &locked)?;
        // The caller may delete the only other copy next.
        File::open(&file)?.sync_all()?;
        File::open(&self.folder)?.sync_all()
    }

    fn lent(&self) -> MutexGuard<'_, HashMap<&'static str, Lent>> {
        self.lent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Encrypts a file from before, and takes it away.
    pub fn take_in(&self, name: &'static str, before: &Path) -> Result<()> {
        if !self.is_on() || !is_real_file(before) {
            return Ok(());
        }
        self.keep(name, &fs::read(before)?)?;
        fs::remove_file(before)
    }

    /// Where a program can use this secret as a file of its own. That is `plain` when this computer can't
    /// encrypt.
    pub fn lend(&self, name: &'static str, plain: &Path) -> Result<PathBuf> {
        let Some((_, memory)) = &self.lock else {
            return Ok(plain.into());
        };
        let mut lent = self.lent();
        self.take_in(name, plain)?;
        let file = memory.join(name);
        // One is there already after this service stopped and started again. It is never older.
        if !file.is_file() {
            make_private_folder(memory)?;
            if let Some(secret) = self.read(name)? {
                loopback::write_private(&file, &secret)?;
            }
            lent.remove(name);
        }
        lent.entry(name).or_insert_with(|| Lent {
            kept: None,
            last: None,
            done: None,
        });
        Ok(file)
    }

    pub fn is_kept(&self, name: &str, plain: &Path) -> bool {
        match &self.lock {
            Some((_, memory)) => {
                memory.join(name).is_file() || self.file(name).is_file() || plain.is_file()
            }
            None => plain.is_file(),
        }
    }

    pub fn forget(&self, name: &str, plain: &Path) -> Result<()> {
        // Nothing may encrypt it again meanwhile.
        let mut lent = self.lent();
        lent.remove(name);
        let memory = self.lock.as_ref().map(|(_, memory)| memory.join(name));
        for file in [Some(plain.into()), memory, Some(self.file(name))] {
            match file.map(fs::remove_file) {
                Some(Err(error)) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Encrypts what programs wrote into their files. With `at_once` it doesn't wait for them to be done.
    pub fn settle(&self, at_once: bool) {
        let Some((_, memory)) = &self.lock else {
            return;
        };
        for (name, lent) in self.lent().iter_mut() {
            let file = memory.join(name);
            let now = look(&file);
            let is_calm = at_once || now == lent.last;
            lent.last = now;
            if now.is_none() || now == lent.done || !is_calm {
                continue;
            }
            if let Err(error) = self.settle_one(name, &file, lent) {
                self.log.problem("locking a sign-in", &error);
            }
            // Not again and again when it fails. The next change brings another try.
            lent.done = now;
        }
    }

    fn settle_one(&self, name: &str, file: &Path, lent: &mut Lent) -> Result<()> {
        let secret = fs::read(file)?;
        let digest = Sha256::digest(&secret).into();
        if lent.kept == Some(digest) {
            return Ok(());
        }
        // After a start, this is the first look at what the disk has.
        let is_same = lent.kept.is_none()
            && self
                .read(name)
                .is_ok_and(|old| old.as_ref() == Some(&secret));
        if !is_same {
            self.keep(name, &secret)?;
        }
        lent.kept = Some(digest);
        Ok(())
    }

    /// For as long as the service runs.
    pub async fn work(self: &Arc<Self>) {
        loop {
            tokio::time::sleep(CALM).await;
            let vault = self.clone();
            let _ = tokio::task::spawn_blocking(move || vault.settle(false)).await;
        }
    }
}

fn look(file: &Path) -> Look {
    let data = fs::metadata(file).ok()?;
    Some((data.modified().ok()?, data.len()))
}

/// A link leads to the file in memory already.
fn is_real_file(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|data| data.is_file())
}

fn make_private_folder(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// Turns the text around with the number of its chip in front. A file `broken` stops it.
    const STAND_IN: &str = r#"
chip="$(cat "$0/chip")"
[ ! -e "$0/broken" ] || { echo "no chip" >&2; exit 1; }
echo "$*" >>"$0/asked"
case "$1" in
encrypt) echo "$chip"; base64 | rev ;;
decrypt) read -r made; [ "$made" = "$chip" ] || { echo "another chip" >&2; exit 1; }; rev | base64 -d ;;
esac"#;

    struct Room(PathBuf);

    impl Room {
        fn new(name: &str) -> Self {
            let room = std::env::temp_dir().join(format!("vault-{name}-{}", std::process::id()));
            fs::create_dir_all(room.join("data")).unwrap();
            fs::write(room.join("chip"), "1").unwrap();
            Self(room)
        }

        fn lock(&self) -> Lock {
            let program = ["sh", "-c", STAND_IN, self.0.to_str().unwrap()];
            Lock {
                program: Some(program.map(Into::into).into()),
                memory: Some(self.0.join("memory")),
            }
        }

        fn open(&self) -> Vault {
            let data = self.0.join("data");
            Vault::open(&data, self.lock(), Arc::new(Log::open(&data)))
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let file = self.0.join(name);
            fs::write(&file, text).unwrap();
            file
        }

        /// Whether this text is anywhere on the disk.
        fn has(&self, text: &str) -> bool {
            let mut grep = Command::new("grep");
            grep.args(["-rqF", "--exclude-dir=memory", "-e", text])
                .arg(&self.0);
            grep.status().unwrap().success()
        }
    }

    impl Drop for Room {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_sign_in_moves_in_and_only_memory_has_it_open() {
        let room = Room::new("lend");
        let plain = room.write("data/sign-in.json", "first-pass");
        let vault = room.open();
        assert!(vault.is_on() && vault.is_kept("sign-in", &plain));
        let lent = vault.lend("sign-in", &plain).unwrap();
        assert!(lent.starts_with(room.0.join("memory")));
        assert_eq!(fs::read_to_string(&lent).unwrap(), "first-pass");
        let folder = fs::metadata(lent.parent().unwrap()).unwrap();
        assert_eq!(folder.permissions().mode() & 0o777, 0o700);
        assert!(!plain.exists() && !room.has("first-pass"));

        // A program renews it, and the vault waits until it is done.
        fs::write(&lent, "second-pass").unwrap();
        vault.settle(false);
        assert_eq!(vault.read("sign-in").unwrap().unwrap(), b"first-pass");
        vault.settle(false);
        assert_eq!(vault.read("sign-in").unwrap().unwrap(), b"second-pass");

        // The computer was off, so memory is empty.
        fs::remove_dir_all(room.0.join("memory")).unwrap();
        let vault = room.open();
        let lent = vault.lend("sign-in", &plain).unwrap();
        assert_eq!(fs::read_to_string(&lent).unwrap(), "second-pass");
        // Only the service stopped, before it could encrypt this.
        fs::write(&lent, "third-pass").unwrap();
        let vault = room.open();
        vault.lend("sign-in", &plain).unwrap();
        vault.settle(true);
        assert_eq!(vault.read("sign-in").unwrap().unwrap(), b"third-pass");
        for secret in ["first-pass", "second-pass", "third-pass"] {
            assert!(!room.has(secret), "not in an argument either");
        }

        vault.forget("sign-in", &plain).unwrap();
        vault.settle(true);
        assert!(!vault.is_kept("sign-in", &plain) && !lent.exists());
    }

    #[test]
    fn what_a_new_chip_cannot_open_is_missing_and_a_short_trouble_loses_nothing() {
        let room = Room::new("chip");
        let vault = room.open();
        vault.keep("keys", b"mine").unwrap();
        room.write("broken", "");
        let vault = room.open();
        assert!(vault.is_on(), "it is only broken for now");
        assert!(vault.read("keys").is_err());
        fs::remove_file(room.0.join("broken")).unwrap();
        assert_eq!(vault.read("keys").unwrap().unwrap(), b"mine");

        room.write("chip", "2");
        assert_eq!(vault.read("keys").unwrap(), None);
        vault.keep("keys", b"new").unwrap();
        assert_eq!(vault.read("keys").unwrap().unwrap(), b"new");
        assert!(room.0.join("data/locked/keys.old").exists());
    }

    #[test]
    fn a_computer_that_cannot_encrypt_keeps_files() {
        let room = Room::new("plain");
        room.write("broken", "");
        let plain = room.write("data/sign-in.json", "pass");
        let vault = room.open();
        assert!(!vault.is_on());
        vault.take_in("sign-in", &plain).unwrap();
        assert_eq!(vault.lend("sign-in", &plain).unwrap(), plain);
        assert!(vault.is_kept("sign-in", &plain));
        vault.forget("sign-in", &plain).unwrap();
        assert!(!plain.exists());
    }

    #[test]
    fn keys_move_out_of_every_file_and_none_is_lost() {
        use contracts::{KeyName, KeyState};

        use crate::facts::FactSites;
        use crate::keys::Keys;

        let room = Room::new("keys");
        let open = || {
            let data = room.0.join("data");
            Keys::new(
                &data,
                Arc::new(room.open()),
                "",
                "",
                "",
                &FactSites::default(),
            )
        };
        room.write(
            "data/keys.json",
            r#"{"tmdb": "film-key", "elevenlabs": "sound-key", "igdb": ""}"#,
        );
        room.write(
            "data/keys.json.txt",
            r#"{"tmdb": "old-key", "igdb": "id:game-key"}"#,
        );
        room.write("data/github.txt", "share-key\n");
        let keys = open();
        keys.settle().unwrap();
        let is = |keys: &Keys, name, key: Option<&str>| {
            assert_eq!(keys.key(name).unwrap().as_deref(), key);
        };
        for keys in [&keys, &open()] {
            is(keys, KeyName::Tmdb, Some("film-key"));
            is(keys, KeyName::Igdb, Some("id:game-key"));
            is(keys, KeyName::Github, Some("share-key"));
            is(keys, KeyName::Anthropic, None);
        }
        assert!(!room.has("-key"), "nothing readable is left");
        let view = keys.view().unwrap();
        assert!(
            view.iter()
                .all(|one| one.locked == (one.state != KeyState::Missing))
        );

        keys.keep(KeyName::Tmdb, "").unwrap();
        keys.keep(KeyName::Anthropic, " text-key ").unwrap();
        // The owner can still use the file, and a mistake in it takes nothing away.
        room.write("data/keys.json", r#"{"github": "newer-key" "#);
        assert!(!keys.view().unwrap_err().to_string().contains("newer"));
        assert!(room.0.join("data/keys.json").exists());
        room.write("data/keys.json", r#"{"github": "newer-key"}"#);
        is(&keys, KeyName::Github, Some("newer-key"));
        let keys = open();
        is(&keys, KeyName::Tmdb, None);
        is(&keys, KeyName::Anthropic, Some("text-key"));
        let kept = room.open().read("keys").unwrap().unwrap();
        assert!(String::from_utf8(kept).unwrap().contains("sound-key"));
        assert!(!room.has("-key"));
    }
}
