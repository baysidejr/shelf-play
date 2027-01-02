//! The owner's own keys for services on the internet. An empty one counts as missing. The vault has them where
//! the computer can encrypt, and takes in what the owner puts in `keys.json`. Elsewhere that file keeps them.
//! They never go into a log, an error, a theme or an answer to the TV app.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use contracts::{KeyName, KeyState, KeyView};
use reqwest::{Client, StatusCode};

use crate::facts::{FactSites, igdb};
use crate::vault::Vault;

/// Windows hides the end of a name, so a new text file can get a second one.
const FILES: [&str; 2] = ["keys.json", "keys.json.txt"];

/// `alone` is a text file that holds just this key.
fn key(data: &Path, name: &str, alone: &str) -> Result<Option<String>> {
    for file in FILES {
        if let Some(text) = read(&data.join(file))? {
            let mut keys = parse(file, &text)?;
            if let Some(key) = keys.remove(name).flatten().and_then(filled) {
                return Ok(Some(key));
            }
        }
    }
    for file in [alone.to_owned(), format!("{alone}.txt")] {
        if let Some(key) = read(&data.join(file))?.and_then(filled) {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

type Entries = BTreeMap<String, Option<String>>;

fn parse(file: &str, text: &str) -> Result<Entries> {
    // The error of the parser can quote a key.
    serde_json::from_str(text).map_err(|error| {
        let place = format!("line {}, column {}", error.line(), error.column());
        Error::new(ErrorKind::InvalidData, format!("{file} at {place}"))
    })
}

/// Lets nobody but the owner read the files with keys, also those from an editor or an older version.
#[cfg(unix)]
fn close(data: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let alone = NAMES.map(|name| place(name).1);
    let alone = alone
        .iter()
        .flat_map(|file| [(*file).to_owned(), format!("{file}.txt")]);
    for file in FILES.map(str::to_owned).into_iter().chain(alone) {
        match fs::set_permissions(data.join(file), fs::Permissions::from_mode(0o600)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// Puts a key into `keys.json`, and leaves the others as they are. An empty key takes away what was there,
/// in all files. Changes nothing when a file can't be read, because the owner's other keys are in it.
fn keep(data: &Path, name: &str, alone: &str, new: &str) -> Result<()> {
    let mut files = Vec::new();
    for file in FILES {
        if let Some(text) = read(&data.join(file))? {
            files.push((file, parse(file, &text)?));
        }
    }
    if !files.iter().any(|(file, _)| *file == FILES[0]) {
        files.insert(0, (FILES[0], BTreeMap::new()));
    }
    for (file, mut keys) in files {
        let wanted = if file == FILES[0] { new.trim() } else { "" };
        if file != FILES[0] && !keys.contains_key(name) {
            continue;
        }
        keys.insert(name.into(), Some(wanted.into()));
        loopback::write_private(&data.join(file), &serde_json::to_vec_pretty(&keys)?)?;
    }
    for file in [alone.to_owned(), format!("{alone}.txt")] {
        if data.join(&file).exists() {
            fs::write(data.join(file), "")?;
        }
    }
    Ok(())
}

fn filled(key: String) -> Option<String> {
    let key = key.trim();
    (!key.is_empty()).then(|| key.to_owned())
}

fn read(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        // Some editors put a mark in front.
        text => Ok(Some(text?.trim_start_matches('\u{feff}').to_owned())),
    }
}

const NAMES: [KeyName; 5] = [
    KeyName::Tmdb,
    KeyName::Anthropic,
    KeyName::Github,
    KeyName::Igdb,
    KeyName::TheGamesDb,
];
/// The name in the vault.
const KEYS: &str = "keys";
const ANSWER: Duration = Duration::from_secs(15);

/// Knows for each key whether its service takes it.
pub struct Keys {
    data: PathBuf,
    vault: Arc<Vault>,
    /// What the vault has, once it was opened.
    opened: Mutex<Option<Entries>>,
    /// One address for each service that answers any good key, and does and costs nothing.
    addresses: HashMap<KeyName, String>,
    /// The key that each answer was about, because the owner can also change the file.
    answers: Mutex<HashMap<KeyName, (String, KeyState)>>,
}

impl Keys {
    pub fn new(
        data: &Path,
        vault: Arc<Vault>,
        films: &str,
        claude: &str,
        github: &str,
        facts: &FactSites,
    ) -> Self {
        let addresses = [
            (KeyName::Tmdb, format!("{films}/configuration")),
            (KeyName::Anthropic, format!("{claude}/v1/models?limit=1")),
            (KeyName::Github, format!("{github}/user")),
            (KeyName::Igdb, facts.igdb_token.clone()),
            // This one counts as one of the thousand or so requests of a month.
            (
                KeyName::TheGamesDb,
                format!("{}/Platforms/ByPlatformID?id=1", facts.the_games_db),
            ),
        ];
        Self {
            data: data.into(),
            vault,
            opened: Mutex::default(),
            addresses: addresses.into(),
            answers: Mutex::default(),
        }
    }

    pub fn view(&self) -> Result<Vec<KeyView>> {
        NAMES
            .into_iter()
            .map(|name| {
                let state = match self.key(name)? {
                    None => KeyState::Missing,
                    Some(key) => match self.answers().get(&name) {
                        Some((about, state)) if *about == key => *state,
                        _ => KeyState::Kept,
                    },
                };
                Ok(self.about(name, state))
            })
            .collect()
    }

    pub fn about(&self, name: KeyName, state: KeyState) -> KeyView {
        KeyView {
            name,
            state,
            locked: self.vault.is_on() && state != KeyState::Missing,
        }
    }

    /// Puts what lies in files into the vault, or at least hides it from others.
    pub fn settle(&self) -> Result<()> {
        if self.vault.is_on() {
            return self.entries().map(drop);
        }
        #[cfg(unix)]
        close(&self.data)?;
        Ok(())
    }

    /// What is in the vault, with what the owner put into a file since.
    fn entries(&self) -> Result<MutexGuard<'_, Option<Entries>>> {
        let mut opened = self.opened.lock().unwrap_or_else(PoisonError::into_inner);
        if opened.is_none() {
            let kept = self.vault.read(KEYS)?;
            *opened = Some(match kept {
                Some(kept) => parse("keys", &String::from_utf8_lossy(&kept))?,
                None => Entries::new(),
            });
        }
        let (files, new) = lying(&self.data)?;
        if !files.is_empty() {
            let mut entries = opened.clone().unwrap_or_default();
            entries.extend(new);
            self.lock_up(&mut opened, entries)?;
            for file in files {
                fs::remove_file(file)?;
            }
        }
        Ok(opened)
    }

    fn lock_up(&self, opened: &mut Option<Entries>, entries: Entries) -> Result<()> {
        if opened.as_ref() != Some(&entries) {
            self.vault.keep(KEYS, &serde_json::to_vec(&entries)?)?;
            *opened = Some(entries);
        }
        Ok(())
    }

    pub fn keep(&self, name: KeyName, new: &str) -> Result<()> {
        let (entry, alone) = place(name);
        if !self.vault.is_on() {
            return keep(&self.data, entry, alone, new);
        }
        let mut opened = self.entries()?;
        let mut entries = opened.clone().unwrap_or_default();
        match filled(new.to_owned()) {
            Some(new) => entries.insert(entry.into(), Some(new)),
            None => entries.remove(entry),
        };
        self.lock_up(&mut opened, entries)
    }

    /// Asks the service whether it takes the key.
    pub async fn check(&self, name: KeyName) -> Result<KeyState> {
        let Some(key) = self.key(name)? else {
            return Ok(KeyState::Missing);
        };
        let state = self.ask(name, &key).await;
        self.answers().insert(name, (key, state));
        Ok(state)
    }

    async fn ask(&self, name: KeyName, key: &str) -> KeyState {
        let Ok(client) = Client::builder()
            .timeout(ANSWER)
            .user_agent("media-center")
            .build()
        else {
            return KeyState::Silent;
        };
        let request = client.get(&self.addresses[&name]);
        let request = match name {
            // They give everybody a short key and a long token.
            KeyName::Tmdb if key.contains('.') => request.bearer_auth(key),
            KeyName::Tmdb => request.query(&[("api_key", key)]),
            KeyName::Anthropic => request
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01"),
            KeyName::Github => request.bearer_auth(key),
            KeyName::Igdb => match igdb::sign_in(&client, &self.addresses[&name], key) {
                Some(request) => request,
                None => return KeyState::Refused,
            },
            KeyName::TheGamesDb => request.query(&[("apikey", key)]),
        };
        match request.send().await.map(|answer| answer.status()) {
            Ok(status) if status.is_success() => KeyState::Works,
            Ok(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => KeyState::Refused,
            // What Twitch says about an ID that it does not know.
            Ok(StatusCode::BAD_REQUEST) if name == KeyName::Igdb => KeyState::Refused,
            // Something in it can't even be sent.
            Err(error) if error.is_builder() => KeyState::Refused,
            _ => KeyState::Silent,
        }
    }

    pub fn key(&self, name: KeyName) -> Result<Option<String>> {
        let (entry, alone) = place(name);
        if !self.vault.is_on() {
            return key(&self.data, entry, alone);
        }
        let opened = self.entries()?;
        let found = opened.as_ref().and_then(|entries| entries.get(entry));
        Ok(found.cloned().flatten().and_then(filled))
    }

    fn answers(&self) -> std::sync::MutexGuard<'_, HashMap<KeyName, (String, KeyState)>> {
        self.answers.lock().expect("nothing panics with this lock")
    }
}

/// The files with keys that are there, and all keys in them that aren't empty. The first file counts.
fn lying(data: &Path) -> Result<(Vec<PathBuf>, Entries)> {
    let (mut files, mut found) = (Vec::new(), Entries::new());
    for name in NAMES {
        let (entry, alone) = place(name);
        for file in [format!("{alone}.txt"), alone.to_owned()] {
            if let Some(text) = read(&data.join(&file))? {
                files.push(data.join(file));
                found.extend(filled(text).map(|key| (entry.to_owned(), Some(key))));
            }
        }
    }
    for file in FILES.into_iter().rev() {
        if let Some(text) = read(&data.join(file))? {
            let entries = parse(file, &text)?.into_iter();
            files.push(data.join(file));
            found.extend(entries.filter_map(|(name, key)| Some((name, Some(filled(key?)?)))));
        }
    }
    Ok((files, found))
}

/// The entry in `keys.json`, and the text file that can hold just this key.
fn place(name: KeyName) -> (&'static str, &'static str) {
    match name {
        KeyName::Tmdb => ("tmdb", "tmdb.txt"),
        KeyName::Anthropic => ("anthropic", "anthropic.txt"),
        KeyName::Github => ("github", "github.txt"),
        KeyName::Igdb => ("igdb", "igdb.txt"),
        KeyName::TheGamesDb => ("thegamesdb", "thegamesdb.txt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_holds_all_keys_and_a_file_can_hold_one() {
        let data = std::env::temp_dir().join(format!("shelf-play-keys-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let write = |name: &str, text: &str| fs::write(data.join(name), text).unwrap();
        let tmdb = || key(&data, "tmdb", "tmdb.txt");
        assert_eq!(tmdb().unwrap(), None);
        write("tmdb.txt.txt", "\u{feff}abc\r\n");
        assert_eq!(tmdb().unwrap(), Some("abc".into()));
        write("tmdb.txt", " \n");
        assert_eq!(tmdb().unwrap(), Some("abc".into()));

        write("keys.json", r#"{"tmdb": "", "another": null}"#);
        assert_eq!(tmdb().unwrap(), Some("abc".into()), "empty is not set");
        write(
            "keys.json",
            "\u{feff}{\"tmdb\": \" def \", \"another\": \"\"}",
        );
        assert_eq!(tmdb().unwrap(), Some("def".into()));
        for broken in [r#"{"tmdb": "secret" "another": ""}"#, r#""secret""#] {
            write("keys.json", broken);
            let error = tmdb().unwrap_err().to_string();
            assert!(
                error.contains("line 1") && !error.contains("secret"),
                "{error}"
            );
            assert!(keep(&data, "tmdb", "tmdb.txt", "new").is_err());
            let text = fs::read_to_string(data.join("keys.json")).unwrap();
            assert_eq!(text, broken, "the owner can still mend it");
        }
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_key_from_settings_leaves_the_others_alone() {
        let data = std::env::temp_dir().join(format!("shelf-play-keep-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        let write = |name: &str, text: &str| fs::write(data.join(name), text).unwrap();
        let read = |name: &str| key(&data, name, "tmdb.txt").unwrap();
        keep(&data, "tmdb", "tmdb.txt", " first ").unwrap();
        assert_eq!(read("tmdb"), Some("first".into()));

        write("keys.json", r#"{"tmdb": "old", "elevenlabs": "sound"}"#);
        write("keys.json.txt", r#"{"tmdb": "older"}"#);
        write("tmdb.txt", "oldest");
        keep(&data, "tmdb", "tmdb.txt", "new").unwrap();
        assert_eq!(read("tmdb"), Some("new".into()));
        assert_eq!(read("elevenlabs"), Some("sound".into()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |name: &str| fs::metadata(data.join(name)).unwrap().permissions().mode();
            assert_eq!(mode("keys.json") & 0o777, 0o600);
            let open = fs::Permissions::from_mode(0o644);
            fs::set_permissions(data.join("keys.json"), open).unwrap();
            close(&data).unwrap();
            for name in ["keys.json", "keys.json.txt", "tmdb.txt"] {
                assert_eq!(mode(name) & 0o777, 0o600, "{name}");
            }
        }
        keep(&data, "tmdb", "tmdb.txt", "").unwrap();
        assert_eq!(read("tmdb"), None, "none of the files brings it back");
        fs::remove_dir_all(data).unwrap();
    }
}
