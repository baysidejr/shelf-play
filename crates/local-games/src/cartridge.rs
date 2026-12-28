//! What is on a drive that serves as a game cartridge. Nothing here decides whether to trust it.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use domain::Id;
use serde::{Deserialize, Serialize};

use crate::{CannotPlay, Contents, PlayTask, Seen, gog_task, inside, scan};

const FILE: &str = "cartridge.json";
const LARGEST: u64 = 16 * 1024;
const VERSION: u32 = 1;
/// Folders that people keep games in, besides the top of the drive.
const GAME_FOLDERS: [&str; 3] = ["", "Games", "GOG Games"];
/// Programs that come with a game and do not start it.
const OTHER_PROGRAMS: [&str; 8] = [
    "crash", "dotnet", "dxsetup", "install", "redist", "setup", "unins", "vcredist",
];
const MOST_GAMES: usize = 50;

/// The file on the drive. It only names things, and never says what to run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub cartridge_id: Id,
    pub work_id: Id,
    pub edition_id: Id,
    pub payload_id: Id,
}

impl Manifest {
    pub fn new(cartridge_id: Id, work_id: Id, edition_id: Id, payload_id: Id) -> Self {
        Self {
            schema_version: VERSION,
            cartridge_id,
            work_id,
            edition_id,
            payload_id,
        }
    }

    /// Returns the exact text too, because the owner approves that and nothing else. `None` when the drive
    /// has no such file.
    pub fn read(drive: &Path) -> std::io::Result<Option<(Self, Vec<u8>)>> {
        let real = drive.canonicalize()?;
        let file = real.join(FILE);
        match file.symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            data => {
                if !data?.is_file() {
                    return Err(ErrorKind::InvalidData.into());
                }
            }
        }
        let mut text = Vec::new();
        fs::File::open(file)?
            .take(LARGEST + 1)
            .read_to_end(&mut text)?;
        if text.len() as u64 > LARGEST {
            return Err(ErrorKind::FileTooLarge.into());
        }
        let manifest: Self = serde_json::from_slice(&text)?;
        if manifest.schema_version != VERSION {
            return Err(ErrorKind::Unsupported.into());
        }
        Ok(Some((manifest, text)))
    }

    /// Writes it to the drive in one step, and returns the exact text.
    pub fn write(&self, drive: &Path) -> std::io::Result<Vec<u8>> {
        let mut text = serde_json::to_vec_pretty(self)?;
        text.push(b'\n');
        let unfinished = drive.join(".cartridge.json.part");
        let mut file = fs::File::create(&unfinished)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(unfinished, drive.join(FILE))?;
        Ok(text)
    }
}

/// How one game on a drive starts. The path is below the top of the drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Payload {
    /// The folder of a GOG game, or a program.
    pub path: String,
    /// GOG's own ID of the game.
    pub gog: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnCartridge {
    pub title: String,
    pub payload: Payload,
}

/// The games on a drive that can go on a cartridge: GOG games, and folders with a program in them.
pub fn games_on(drive: &Path) -> std::io::Result<Vec<OnCartridge>> {
    let drive = drive.canonicalize()?;
    let mut games = Vec::new();
    for folder in GAME_FOLDERS {
        let below = |name: &str| match folder {
            "" => name.to_owned(),
            _ => format!("{folder}/{name}"),
        };
        let root = if folder.is_empty() {
            drive.clone()
        } else if let Some(found) = inside(&drive, folder) {
            found
        } else {
            continue;
        };
        if let Seen::Games { found, .. } = scan(&root, &Contents::Gog) {
            games.extend(found.into_iter().map(|game| OnCartridge {
                title: game.title,
                payload: Payload {
                    path: below(&game.relative_path),
                    gog: Some(game.external_id),
                },
            }));
        }
        for name in names(&root) {
            let path = below(&name);
            let known = games.iter().any(|game| game.payload.path == path);
            if known || GAME_FOLDERS.contains(&name.as_str()) {
                continue;
            }
            let Some(folder) = inside(&drive, &path).filter(|folder| folder.is_dir()) else {
                continue;
            };
            let programs: Vec<String> = names(&folder)
                .into_iter()
                .filter(|program| {
                    is_program(program)
                        && inside(&drive, &format!("{path}/{program}"))
                            .is_some_and(|file| file.is_file())
                })
                .collect();
            for program in &programs {
                let stem = program.rsplit_once('.').map_or("", |(stem, _)| stem);
                games.push(OnCartridge {
                    title: match programs.len() {
                        1 => name.clone(),
                        _ => format!("{name} ({stem})"),
                    },
                    payload: Payload {
                        path: format!("{path}/{program}"),
                        gog: None,
                    },
                });
            }
        }
    }
    games.truncate(MOST_GAMES);
    Ok(games)
}

/// What starting a game on a drive would run right now.
pub fn cartridge_task(drive: &Path, payload: &Payload) -> Result<PlayTask, CannotPlay> {
    if let Some(game) = &payload.gog {
        return gog_task(drive, &payload.path, game);
    }
    let real = drive.canonicalize().map_err(|_| CannotPlay::Missing)?;
    let found = inside(&real, &payload.path).filter(|file| file.is_file());
    found.ok_or(CannotPlay::Missing)?;
    let program = drive.join(&payload.path);
    Ok(PlayTask {
        folder: program.parent().unwrap_or(drive).to_owned(),
        program,
        arguments: String::new(),
        is_launcher: false,
    })
}

fn is_program(name: &str) -> bool {
    let endings: &[&str] = if cfg!(windows) {
        &["exe"]
    } else {
        &["exe", "sh", "x86_64"]
    };
    let Some((stem, ending)) = name.rsplit_once('.') else {
        return false;
    };
    let stem = stem.to_lowercase();
    endings.contains(&ending.to_lowercase().as_str())
        && !OTHER_PROGRAMS.iter().any(|other| stem.contains(other))
}

/// The visible names in a folder, in order. A folder that can't be read has none.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| !name.starts_with(['.', '$']) && name != "System Volume Information")
        .collect();
    names.sort();
    names
}
