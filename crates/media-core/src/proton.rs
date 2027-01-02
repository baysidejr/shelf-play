//! Games for Windows on Linux. Proton runs them, and umu gets Proton and starts it in the same way as Steam
//! does: <https://github.com/Open-Wine-Components/umu-launcher>.

use std::ffi::OsString;
use std::io::Result;
use std::path::{Path, PathBuf};

use desktop::{Arguments, Program};
use library::Approved;
use local_games::Payload;

/// Whether the system can't start this program by itself.
pub fn is_needed(program: &Path) -> bool {
    let ending = program.extension().unwrap_or_default();
    cfg!(not(windows))
        && ["exe", "bat", "cmd"]
            .iter()
            .any(|one| ending.eq_ignore_ascii_case(one))
}

pub fn umu() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .map(|folder| folder.join("umu-run"))
        .find(|program| program.is_file())
}

/// The same game on a drive and on this computer shares what it saved.
pub fn gog(game: &str) -> String {
    format!("gog-{game}")
}

pub fn cartridge(approved: &Approved) -> String {
    match serde_json::from_str::<Payload>(&approved.payload) {
        Ok(Payload {
            gog: Some(game), ..
        }) => gog(&game),
        Ok(Payload { path, .. }) => format!("cartridge-{}-{path}", approved.device),
        Err(_) => format!("cartridge-{}", approved.device),
    }
}

/// What our own system got already, in the folder where Steam and umu look too. umu asks GitHub for the newest one
/// each time, and GitHub refuses that to whoever asks often.
fn newest() -> Option<OsString> {
    let home = std::env::var_os("HOME")?;
    newest_in(&Path::new(&home).join(".local/share/Steam/compatibilitytools.d"))
}

fn newest_in(folder: &Path) -> Option<OsString> {
    let all = std::fs::read_dir(folder).ok()?.flatten();
    let versions = all.filter_map(|one| {
        let name = one.file_name().into_string().ok()?;
        // Newer ones also name the processor: GE-Proton11-18-x86_64.
        let mut parts = name.strip_prefix("GE-Proton")?.split('-');
        let (major, minor) = (parts.next()?, parts.next()?);
        let version: (u32, u32) = (major.parse().ok()?, minor.parse().ok()?);
        let whole = one.path().join("proton").is_file();
        whole.then(|| (version, one.path().into_os_string()))
    });
    versions.max().map(|(_, path)| path)
}

/// Each game gets a Windows of its own, next to the library, because games save there and a library is copied
/// often. `name` is anything that stays the same for the game.
pub fn wrap(umu: PathBuf, program: Program, data: &Path, name: &str) -> Result<Program> {
    let name = name.replace(|letter: char| !letter.is_ascii_alphanumeric(), "-");
    let all = data.with_file_name("windows-games");
    let windows = all.join(name);
    std::fs::create_dir_all(&windows)?;
    let mut arguments = vec![program.path.into_os_string()];
    match program.arguments {
        Arguments::List(list) => arguments.extend(list),
        #[cfg(not(windows))]
        Arguments::Line(line) => {
            arguments.extend(desktop::split(&line).into_iter().map(Into::into));
        }
        #[cfg(windows)]
        Arguments::Line(line) => arguments.push(line.into()),
    }
    Ok(Program {
        path: umu,
        folder: program.folder,
        arguments: Arguments::List(arguments),
        environment: vec![
            ("WINEPREFIX", windows.into()),
            // The newest one of the community. It plays more films and older games than Valve's own.
            ("PROTONPATH", newest().unwrap_or("GE-Proton".into())),
            ("GAMEID", "umu-default".into()),
            ("STORE", "gog".into()),
        ],
        says: Some(all.join("last-start.txt")),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn the_newest_proton_runs_games() {
        let folder = std::env::temp_dir().join(format!("protons-{}", std::process::id()));
        for name in [
            "GE-Proton9-27",
            "GE-Proton10-9",
            "GE-Proton10-12-x86_64",
            "SLR-1-2",
        ] {
            fs::create_dir_all(folder.join(name)).unwrap();
            fs::write(folder.join(name).join("proton"), "").unwrap();
        }
        // This one is not complete.
        fs::create_dir_all(folder.join("GE-Proton11-1")).unwrap();
        let expected = folder.join("GE-Proton10-12-x86_64").into_os_string();
        assert_eq!(newest_in(&folder), Some(expected));
        assert_eq!(newest_in(&folder.join("nowhere")), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_game_for_windows_gets_a_windows_of_its_own() {
        let folder = std::env::temp_dir().join(format!("shelf-play-proton-{}", std::process::id()));
        fs::create_dir_all(folder.join("game")).unwrap();
        let umu = folder.join("umu-run");
        let script =
            "#!/bin/sh\nprintf '%s\\n' \"$PWD\" \"$WINEPREFIX\" \"$PROTONPATH\" \"$@\" > ../told\n";
        fs::write(&umu, script).unwrap();
        fs::set_permissions(&umu, fs::Permissions::from_mode(0o755)).unwrap();
        let game = Program {
            path: folder.join("game/Steel.EXE"),
            folder: folder.join("game"),
            arguments: Arguments::Line(r#"-conf "..\a b.conf""#.into()),
            environment: Vec::new(),
            says: None,
        };
        assert!(is_needed(&game.path));
        assert!(!is_needed(Path::new("steel.x86_64")));

        let program = wrap(umu, game, &folder.join("library"), "gog-21/a").unwrap();
        // Another test may hold the new script open for a moment.
        let mut child = (0..100)
            .find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                desktop::start(&program).ok()
            })
            .unwrap();
        assert!(child.wait().unwrap().success());
        let told = fs::read_to_string(folder.join("told")).unwrap();
        let windows = folder.join("windows-games/gog-21-a");
        assert!(windows.is_dir());
        let expected = [
            folder.join("game").canonicalize().unwrap(),
            windows,
            newest().unwrap_or("GE-Proton".into()).into(),
            folder.join("game/Steel.EXE"),
            "-conf".into(),
            r"..\a b.conf".into(),
        ];
        assert_eq!(
            told.lines().map(PathBuf::from).collect::<Vec<_>>(),
            expected
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
