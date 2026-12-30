//! What the owner chose for this computer in Settings: the player for films, the country of the stores, and whether the TV app
//! opens at sign-in.

use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use contracts::{ChoicesView, Choose, FilmPlayer, Scraper, Sounds};
use serde::{Deserialize, Serialize};

use crate::login_agent::LoginAgent;
use crate::stores::{Country, country};

const FILE: &str = "choices.json";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Kept {
    #[serde(default)]
    player: Option<FilmPlayer>,
    #[serde(default)]
    store_country: Option<String>,
    #[serde(default)]
    large_text: bool,
    #[serde(default)]
    reduced_motion: bool,
    #[serde(default)]
    sounds: Sounds,
    #[serde(default)]
    no_store_facts: bool,
    #[serde(default)]
    scraper: Scraper,
    #[serde(default)]
    no_timeline_pictures: bool,
    #[serde(default)]
    front_panel: bool,
}

fn kept(data: &Path) -> Result<Kept> {
    match fs::read(data.join(FILE)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Kept::default()),
        text => Ok(serde_json::from_slice(&text?)?),
    }
}

fn keep(data: &Path, kept: &Kept) -> Result<()> {
    let draft = data.join("choices.tmp");
    fs::write(&draft, serde_json::to_vec_pretty(kept)?)?;
    fs::rename(draft, data.join(FILE))
}

/// `None` before the owner chose one.
pub fn store_country(data: &Path) -> Result<Option<&'static Country>> {
    Ok(kept(data)?.store_country.as_deref().and_then(country))
}

/// Before the owner chose in Settings, their `player.json` counts if there is one.
pub fn film_player(data: &Path) -> Result<FilmPlayer> {
    Ok(match kept(data)?.player {
        Some(player) => player,
        None if data.join("player.json").exists() => FilmPlayer::Own,
        None => FilmPlayer::System,
    })
}

/// Whether the stores are asked about games, and who else.
pub fn facts(data: &Path) -> Result<(bool, Scraper)> {
    let kept = kept(data)?;
    Ok((!kept.no_store_facts, kept.scraper))
}

/// Whether events of histories get pictures.
pub fn timeline_pictures(data: &Path) -> Result<bool> {
    Ok(!kept(data)?.no_timeline_pictures)
}

/// Whether the display on the front of this computer is used.
pub fn front_panel(data: &Path) -> Result<bool> {
    Ok(kept(data)?.front_panel)
}

pub fn view(data: &Path) -> Result<ChoicesView> {
    let mut players = vec![FilmPlayer::System];
    players.extend(power_dvd().map(|_| FilmPlayer::PowerDvd));
    players.extend(vlc().map(|_| FilmPlayer::Vlc));
    if data.join("player.json").exists() {
        players.push(FilmPlayer::Own);
    }
    let opens_at_sign_in = match (
        Installation::of_this_program(),
        LoginAgent::of_this_program(),
    ) {
        (Some(installation), _) => Some(installation.opens_tv()?),
        (None, Some(agent)) => Some(agent.opens_tv()),
        (None, None) => None,
    };
    let kept = kept(data)?;
    Ok(ChoicesView {
        opens_at_sign_in,
        player: film_player(data)?,
        players,
        large_text: kept.large_text,
        reduced_motion: kept.reduced_motion,
        sounds: kept.sounds,
        store_facts: !kept.no_store_facts,
        scraper: kept.scraper,
        timeline_pictures: !kept.no_timeline_pictures,
        front_panel: kept.front_panel,
    })
}

/// Fails with `NotFound` when something that was chosen is not on this computer.
pub fn choose(data: &Path, wanted: &Choose) -> Result<()> {
    if let Some(player) = wanted.player {
        if !view(data)?.players.contains(&player) {
            return Err(ErrorKind::NotFound.into());
        }
        let kept = Kept {
            player: Some(player),
            ..kept(data)?
        };
        keep(data, &kept)?;
    }
    if let Some(code) = &wanted.store_country {
        let country = country(code).ok_or(ErrorKind::NotFound)?;
        let kept = Kept {
            store_country: Some(country.code.into()),
            ..kept(data)?
        };
        keep(data, &kept)?;
    }
    let is_kept_here = wanted.large_text.is_some()
        || wanted.reduced_motion.is_some()
        || wanted.sounds.is_some()
        || wanted.store_facts.is_some()
        || wanted.scraper.is_some()
        || wanted.timeline_pictures.is_some()
        || wanted.front_panel.is_some();
    if is_kept_here {
        let mut kept = kept(data)?;
        kept.large_text = wanted.large_text.unwrap_or(kept.large_text);
        kept.reduced_motion = wanted.reduced_motion.unwrap_or(kept.reduced_motion);
        kept.sounds = wanted.sounds.unwrap_or(kept.sounds);
        kept.no_store_facts = wanted.store_facts.map_or(kept.no_store_facts, |on| !on);
        kept.scraper = wanted.scraper.unwrap_or(kept.scraper);
        kept.no_timeline_pictures = wanted
            .timeline_pictures
            .map_or(kept.no_timeline_pictures, |on| !on);
        kept.front_panel = wanted.front_panel.unwrap_or(kept.front_panel);
        keep(data, &kept)?;
    }
    if let Some(opens) = wanted.opens_at_sign_in {
        if let Some(installation) = Installation::of_this_program() {
            installation.open_tv(data, opens)?;
        } else {
            let agent = LoginAgent::of_this_program().ok_or(ErrorKind::NotFound)?;
            agent.open_tv(data, opens)?;
        }
    }
    Ok(())
}

/// The newest PowerDVD on this computer.
pub fn power_dvd() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let folders = ["ProgramFiles", "ProgramFiles(x86)"];
    let folders = folders.into_iter().filter_map(std::env::var_os);
    newest_power_dvd(folders.map(PathBuf::from))
}

/// VLC in the place where its installer puts it.
pub fn vlc() -> Option<PathBuf> {
    let program = if cfg!(windows) {
        let folder = std::env::var_os("ProgramFiles")?;
        Path::new(&folder).join("VideoLAN/VLC/vlc.exe")
    } else if cfg!(target_os = "macos") {
        "/Applications/VLC.app/Contents/MacOS/VLC".into()
    } else {
        "/usr/bin/vlc".into()
    };
    program.is_file().then_some(program)
}

/// Older versions are in `CyberLink/PowerDVD21`, and newer ones in `CyberLink/PowerDVD/24.0.2312.62`.
fn newest_power_dvd(folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let mut found = Vec::new();
    for (name, folder) in folders.flat_map(|folder| below(&folder.join("CyberLink"))) {
        let Some(version) = name.strip_prefix("PowerDVD") else {
            continue;
        };
        found.extend(below(&folder));
        found.push((version.trim().to_owned(), folder));
    }
    found
        .into_iter()
        .map(|(version, folder)| (numbers(&version), folder.join("PowerDVD.exe")))
        .filter(|(_, program)| program.is_file())
        .max()
        .map(|(_, program)| program)
}

/// The names and paths of what is in a folder.
fn below(folder: &Path) -> Vec<(String, PathBuf)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
        .collect()
}

fn numbers(version: &str) -> Vec<u32> {
    let parts = version.split('.').map_while(|part| part.parse().ok());
    parts.collect()
}

/// The folder that `media-center-setup` made for all versions.
struct Installation {
    programs: PathBuf,
    /// Of the version that runs now.
    setup: PathBuf,
}

/// The part of `installed.json` that matters here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Installed {
    #[serde(default)]
    tv_at_sign_in: bool,
}

impl Installation {
    fn of_this_program() -> Option<Self> {
        Self::of(&std::env::current_exe().ok()?)
    }

    /// `program` is in `versions/<name>` when it is installed.
    fn of(program: &Path) -> Option<Self> {
        let folder = program.parent()?;
        let programs = folder.parent()?.parent()?;
        let name = format!("media-center-setup{}", std::env::consts::EXE_SUFFIX);
        let setup = folder.join(name);
        let is_installed = programs.join("installed.json").is_file() && setup.is_file();
        is_installed.then(|| Self {
            programs: programs.into(),
            setup,
        })
    }

    fn opens_tv(&self) -> Result<bool> {
        let text = fs::read(self.programs.join("installed.json"))?;
        Ok(serde_json::from_slice::<Installed>(&text)?.tv_at_sign_in)
    }

    fn open_tv(&self, data: &Path, opens: bool) -> Result<()> {
        let mut command = Command::new(&self.setup);
        command.arg("--programs").arg(&self.programs);
        command.arg("--data").arg(data);
        command.arg(if opens {
            "--tv-at-sign-in"
        } else {
            "--no-tv-at-sign-in"
        });
        command.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let output = command.output()?;
        if output.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&output.stderr);
        Err(Error::other(text.trim().to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(name: &str) -> PathBuf {
        let name = format!("shelf-play-{name}-{}", std::process::id());
        let room = std::env::temp_dir().join(name);
        fs::create_dir_all(&room).unwrap();
        room
    }

    #[test]
    fn the_newest_power_dvd_is_found() {
        let room = room("power-dvd");
        for name in ["PowerDVD9", "PowerDVD21", "PowerDVD30", "PowerDirector"] {
            fs::create_dir_all(room.join("CyberLink").join(name)).unwrap();
        }
        let find = || newest_power_dvd([room.join("gone"), room.clone()].into_iter());
        assert_eq!(find(), None);
        for name in ["PowerDVD9", "PowerDVD21", "PowerDirector"] {
            let folder = room.join("CyberLink").join(name);
            fs::write(folder.join("PowerDVD.exe"), "").unwrap();
        }
        let newest = room.join("CyberLink/PowerDVD21/PowerDVD.exe");
        assert_eq!(find(), Some(newest));
        for version in ["24.0.2312.62", "24.0.988.1", "Language"] {
            let folder = room.join("CyberLink/PowerDVD").join(version);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("PowerDVD.exe"), "").unwrap();
        }
        let newest = room.join("CyberLink/PowerDVD/24.0.2312.62/PowerDVD.exe");
        assert_eq!(find(), Some(newest));
        fs::remove_dir_all(room).unwrap();
    }

    #[test]
    fn a_choice_in_settings_leaves_the_players_file_alone() {
        let data = room("choices");
        assert_eq!(film_player(&data).unwrap(), FilmPlayer::System);
        let choose = |player| {
            let wanted = Choose {
                player: Some(player),
                ..Choose::default()
            };
            super::choose(&data, &wanted)
        };
        let gone = choose(FilmPlayer::Own).unwrap_err();
        assert_eq!(gone.kind(), ErrorKind::NotFound);

        fs::write(data.join("player.json"), "{}").unwrap();
        assert_eq!(film_player(&data).unwrap(), FilmPlayer::Own);
        choose(FilmPlayer::System).unwrap();
        assert_eq!(film_player(&data).unwrap(), FilmPlayer::System);
        assert!(view(&data).unwrap().players.contains(&FilmPlayer::Own));
        let country = |code: &str| {
            let wanted = Choose {
                store_country: Some(code.into()),
                ..Choose::default()
            };
            super::choose(&data, &wanted)
        };
        assert!(country("XX").is_err());
        country("CA").unwrap();
        // One choice leaves the other as it is.
        choose(FilmPlayer::Own).unwrap();
        assert_eq!(store_country(&data).unwrap().unwrap().code, "CA");
        assert_eq!(film_player(&data).unwrap(), FilmPlayer::Own);
        let larger = Choose {
            large_text: Some(true),
            ..Choose::default()
        };
        super::choose(&data, &larger).unwrap();
        let now = view(&data).unwrap();
        assert!(now.large_text && !now.reduced_motion);
        assert_eq!(now.sounds, Sounds::Normal);
        let silent = Choose {
            sounds: Some(Sounds::Off),
            ..Choose::default()
        };
        super::choose(&data, &silent).unwrap();
        let now = view(&data).unwrap();
        assert!(now.sounds == Sounds::Off && now.large_text);
        assert_eq!(now.player, FilmPlayer::Own);
        assert_eq!(facts(&data).unwrap(), (true, Scraper::Off));
        let more = Choose {
            store_facts: Some(false),
            scraper: Some(Scraper::Igdb),
            ..Choose::default()
        };
        super::choose(&data, &more).unwrap();
        assert_eq!(facts(&data).unwrap(), (false, Scraper::Igdb));
        assert_eq!(view(&data).unwrap().sounds, Sounds::Off);
        assert!(
            !front_panel(&data).unwrap(),
            "it is off until somebody turns it on"
        );
        let shows = Choose {
            front_panel: Some(true),
            ..Choose::default()
        };
        super::choose(&data, &shows).unwrap();
        assert!(front_panel(&data).unwrap());
        assert_eq!(facts(&data).unwrap(), (false, Scraper::Igdb));
        assert_eq!(fs::read(data.join("player.json")).unwrap(), b"{}");
        fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn only_an_installed_program_can_open_at_sign_in() {
        let room = room("installation");
        let folder = room.join("versions/one");
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("media-core");
        let setup = format!("media-center-setup{}", std::env::consts::EXE_SUFFIX);
        fs::write(folder.join(setup), "").unwrap();
        assert!(Installation::of(&program).is_none());
        // An older version did not say whether the TV app opens.
        fs::write(room.join("installed.json"), r#"{"atSignIn": true}"#).unwrap();
        let installation = Installation::of(&program).unwrap();
        assert!(!installation.opens_tv().unwrap());
        fs::write(room.join("installed.json"), r#"{"tvAtSignIn": true}"#).unwrap();
        assert!(installation.opens_tv().unwrap());
        fs::remove_dir_all(room).unwrap();
    }
}
