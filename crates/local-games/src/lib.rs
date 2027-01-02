//! Finds installed games and films in folders that the owner approved, from the files that Steam and the GOG
//! installers leave next to them. Needs no account, network or running client.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use domain::{Found, Provider, WorkKind};
use serde::{Deserialize, Serialize};

mod cartridge;
mod movies;
mod pictures;
mod play;
mod vdf;

pub use cartridge::{Manifest, OnCartridge, Payload, cartridge_task, games_on};
pub use movies::{Film, film, film_in, is_disc};
pub use pictures::Clients;
pub use play::{CannotPlay, PlayTask, gog_task};

const FILE_LIMIT: u64 = 1024 * 1024;

/// What is under an approved folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Contents {
    /// A Steam library: the folder that holds `steamapps`.
    Steam,
    /// Holds one folder per game, as the GOG installers make them.
    Gog,
    /// Films, as files and as copies of whole discs.
    Movies,
    /// One game that the owner registered by hand. Its path leads to the file that starts it.
    Manual(Found),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// The folder is not there. Its drive may be unplugged, which says nothing about its games.
    Gone,
    /// `complete` is false when something could not be read, so a missing game proves nothing.
    Games { found: Vec<Found>, complete: bool },
}

/// Looks through one approved folder.
pub fn scan(root: &Path, contents: &Contents) -> Seen {
    // Without the real path, a link could lead the scan out of the folder.
    let Ok(root) = fs::canonicalize(root) else {
        return Seen::Gone;
    };
    let result = match contents {
        Contents::Steam => steam(&root),
        Contents::Gog => gog(&root),
        Contents::Movies => movies::movies(&root),
        Contents::Manual(game) => {
            let there = inside(&root, &game.relative_path).is_some_and(|path| path.is_file());
            Ok((there.then(|| game.clone()).into_iter().collect(), true))
        }
    };
    match result {
        Ok((found, complete)) => Seen::Games { found, complete },
        Err(error) if error.kind() == ErrorKind::NotFound => Seen::Gone,
        Err(_) => Seen::Games {
            found: Vec::new(),
            complete: false,
        },
    }
}

/// The Steam libraries that the client knows about, including ones on drives that are unplugged.
pub fn steam_libraries(steam: &Path) -> std::io::Result<Vec<PathBuf>> {
    let text = read(&steam.join("steamapps/libraryfolders.vdf"))?;
    let list = vdf::parse(&text).ok_or(ErrorKind::InvalidData)?;
    let folders = list.get("libraryfolders").ok_or(ErrorKind::InvalidData)?;
    Ok(folders
        .children()
        .filter_map(|folder| folder.get("path")?.text())
        .map(PathBuf::from)
        .collect())
}

/// A game that Steam is getting, or could not get yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub external_id: String,
    pub title: String,
    /// `None` before Steam knows how much there is to get.
    pub percent: Option<u8>,
}

/// What Steam gets into a library now. Empty for a library that can't be read.
pub fn steam_downloads(root: &Path) -> Vec<Download> {
    let Ok(entries) = fs::read_dir(root.join("steamapps")) else {
        return Vec::new();
    };
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let mut all: Vec<Download> = names
        .filter(|name| name.starts_with("appmanifest_") && name.ends_with(".acf"))
        .filter_map(|name| download(&read(&root.join("steamapps").join(name)).ok()?))
        .collect();
    all.sort_by(|one, other| one.external_id.cmp(&other.external_id));
    all
}

fn download(text: &str) -> Option<Download> {
    let file = vdf::parse(text)?;
    let app = file.get("AppState")?;
    let field = |name: &str| app.get(name)?.text();
    let (id, name) = (field("appid")?, app_name(app)?);
    let state: u32 = field("StateFlags")?.parse().ok()?;
    if state & (INSTALLED | UNINSTALLED) != 0 || is_tool(id, name) {
        return None;
    }
    let number = |name: &str| field(name)?.parse::<u64>().ok();
    let all = number("BytesToDownload").filter(|all| *all > 0);
    let percent = all
        .zip(number("BytesDownloaded"))
        .and_then(|(all, done)| u8::try_from(done.min(all).saturating_mul(100) / all).ok());
    Some(Download {
        external_id: id.to_owned(),
        title: name.to_owned(),
        percent,
    })
}

/// Steam uses the folder while it has not looked up the real name yet.
fn app_name(app: &vdf::Node) -> Option<&str> {
    let name = app.get("name")?.text()?;
    match name.starts_with("appid_") {
        true => app.get("installdir")?.text(),
        false => Some(name),
    }
}

const UNINSTALLED: u32 = 1;
const INSTALLED: u32 = 4;

/// What games share, and no game itself.
fn is_tool(id: &str, name: &str) -> bool {
    const SHARED_FILES: &str = "228980";
    const STEAM_VR: &str = "250820";
    [SHARED_FILES, STEAM_VR].contains(&id)
        || ["Proton ", "Steam Linux Runtime"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

type Games = std::io::Result<(Vec<Found>, bool)>;

fn steam(root: &Path) -> Games {
    let mut found = Vec::new();
    let mut complete = true;
    for entry in fs::read_dir(root.join("steamapps"))? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("appmanifest_") || !name.ends_with(".acf") {
            continue;
        }
        let text = read(&root.join("steamapps").join(name));
        match text.ok().and_then(|text| manifest(root, &text)) {
            Some(SteamEntry::Game(game)) => found.push(game),
            Some(SteamEntry::Other) => {}
            // Steam may be writing it right now.
            None => complete = false,
        }
    }
    Ok((sorted(found), complete))
}

enum SteamEntry {
    Game(Found),
    /// Not installed, or not a game.
    Other,
}

fn manifest(root: &Path, text: &str) -> Option<SteamEntry> {
    let file = vdf::parse(text)?;
    let app = file.get("AppState")?;
    let field = |name: &str| app.get(name)?.text();
    let (id, name) = (field("appid")?, app_name(app)?);
    let folder = format!("steamapps/common/{}", field("installdir")?);
    let state: u32 = field("StateFlags")?.parse().ok()?;
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if is_tool(id, name) || state & INSTALLED == 0 || inside(root, &folder).is_none() {
        return Some(SteamEntry::Other);
    }
    Some(SteamEntry::Game(game(Provider::Steam, id, name, folder)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogInfo {
    game_id: String,
    root_game_id: Option<String>,
    name: String,
}

fn gog(root: &Path) -> Games {
    let mut found = Vec::new();
    let mut complete = true;
    for entry in fs::read_dir(root)? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else {
            complete = false;
            continue;
        };
        let Some(folder) = inside(root, name).filter(|path| path.is_dir()) else {
            continue;
        };
        // On a Mac the same file is inside the app.
        for part in ["", "Contents/Resources"] {
            match gog_game(&folder.join(part), name) {
                Ok(Some(game)) => found.push(game),
                Ok(None) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(_) => complete = false,
            }
        }
    }
    Ok((sorted(found), complete))
}

/// The files in which a GOG installer describes a game and its add-ons.
fn game_infos(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("goggame-") && name.ends_with(".info") {
            files.push(entry.path());
        }
    }
    Ok(files)
}

/// A folder can hold one such file for the game and one for each of its add-ons.
fn gog_game(folder: &Path, relative: &str) -> std::io::Result<Option<Found>> {
    for file in game_infos(folder)? {
        let text = read(&file)?;
        let info: GogInfo = serde_json::from_str(text.trim_start_matches('\u{feff}'))?;
        if info.root_game_id.is_none_or(|root| root == info.game_id) {
            let relative = relative.to_owned();
            return Ok(Some(game(
                Provider::Gog,
                &info.game_id,
                &info.name,
                relative,
            )));
        }
    }
    Ok(None)
}

fn game(provider: Provider, id: &str, title: &str, relative_path: String) -> Found {
    Found {
        kind: WorkKind::Game,
        provider,
        external_id: id.to_owned(),
        title: title.to_owned(),
        relative_path,
    }
}

fn sorted(mut found: Vec<Found>) -> Vec<Found> {
    found.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    found
}

/// The real path of something under the root, unless it is missing or a link leads elsewhere.
fn inside(root: &Path, relative: &str) -> Option<PathBuf> {
    if !domain::is_contained(relative) {
        return None;
    }
    let path = fs::canonicalize(root.join(relative)).ok()?;
    path.starts_with(root).then_some(path)
}

fn read(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(FILE_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > FILE_LIMIT {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
