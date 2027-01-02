//! Starts a copy on this computer: GOG games directly, Steam games through the Steam client, and films
//! in the player that the owner chose, or in the one that this computer uses for them.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use broker::{End, Launcher, Started};
use contracts::{DiscKind, FilmPlayer};
use desktop::{Arguments, Program};
use domain::Provider;
use library::{Approved, Installed};
use local_games::{CannotPlay, Contents, Film, PlayTask, Seen, film, gog_task, scan};
use serde::Deserialize;

use crate::cartridges::{Distrust, Drives, find};
use crate::choices::{brings_vlc, film_player, power_dvd, vlc};
use crate::discs;
#[cfg(target_os = "linux")]
use crate::film_remote::FilmRemote;
use crate::protected;
use crate::proton;
use crate::roots::{Root, read_roots};

/// A program that ends sooner may have opened the real game, or crashed.
const TOO_SOON: Duration = Duration::from_secs(20);
/// Getting Proton can take this long to fail.
const RIGHT_AWAY: Duration = Duration::from_secs(90);
const NO_PROTON: &str = "NO_PROTON";

pub struct ThisComputer {
    data: PathBuf,
    drives: Drives,
}

impl ThisComputer {
    pub fn new(data: &Path, drives: Drives) -> Self {
        Self {
            data: data.into(),
            drives,
        }
    }
}

impl Launcher for ThisComputer {
    async fn start(&self, copy: &Installed) -> Started {
        let (data, drives, copy) = (self.data.clone(), self.drives.clone(), copy.clone());
        // A sleeping drive can take seconds.
        tokio::task::spawn_blocking(move || match &copy.cartridge {
            Some(approved) => cartridge(&data, &drives, approved),
            None if copy.provider == Provider::Disc => disc(&data, &drives, &copy),
            None => start(&data, &copy),
        })
        .await
        .unwrap_or(Started::Unknown)
    }
}

fn start(data: &Path, copy: &Installed) -> Started {
    let Ok(roots) = read_roots(data) else {
        return Started::No("COPY_MISSING");
    };
    let Some(root) = roots.into_iter().find(|root| root.name == copy.root_ref) else {
        return Started::No("COPY_MISSING");
    };
    match copy.provider {
        Provider::Steam if root.contents == Contents::Steam => steam(&root, copy),
        Provider::Gog if root.contents == Contents::Gog => gog(data, &root, copy),
        Provider::File if root.contents == Contents::Movies => movie(data, &root, copy),
        _ => Started::No("NOT_SUPPORTED"),
    }
}

fn steam(root: &Root, copy: &Installed) -> Started {
    // Steam would offer to install a game that is gone.
    let there = match scan(&root.path, &root.contents) {
        Seen::Games { found, .. } => found
            .iter()
            .any(|game| game.external_id == copy.external_id),
        Seen::Gone => false,
    };
    if !there {
        return Started::No("COPY_MISSING");
    }
    let Ok(app) = copy.external_id.parse() else {
        return Started::No("NOT_SUPPORTED");
    };
    match desktop::start_with_steam(app) {
        Ok(()) => Started::HandedOff,
        Err(_) => Started::No("NO_STEAM"),
    }
}

fn gog(data: &Path, root: &Root, copy: &Installed) -> Started {
    let task = match gog_task(&root.path, &copy.relative_path, &copy.external_id) {
        Ok(task) => task,
        Err(CannotPlay::Missing) => return Started::No("COPY_MISSING"),
        Err(CannotPlay::Unclear) => return Started::No("NOT_SUPPORTED"),
    };
    play(data, task, &proton::gog(&copy.external_id))
}

/// `name` is what the game's own Windows is called, where it needs one.
fn play(data: &Path, task: PlayTask, name: &str) -> Started {
    let for_windows = proton::is_needed(&task.program);
    let program = Program {
        path: task.program,
        folder: task.folder,
        arguments: Arguments::Line(task.arguments),
        environment: Vec::new(),
        says: None,
    };
    let program = match proton::umu() {
        _ if !for_windows => program,
        Some(umu) => match proton::wrap(umu, program, data, name) {
            Ok(program) => program,
            Err(_) => return Started::No("DID_NOT_START"),
        },
        None => return Started::No("WRONG_SYSTEM"),
    };
    let started = run_for(&program, TOO_SOON, for_windows.then_some(NO_PROTON));
    match (started, task.is_launcher) {
        (Started::Running(_), true) => Started::HandedOff,
        (started, _) => started,
    }
}

/// Checks everything that the owner approved right before the start.
fn cartridge(data: &Path, drives: &Drives, approved: &Approved) -> Started {
    match find(drives, approved) {
        Ok(task) => play(data, task, &proton::cartridge(approved)),
        Err(Distrust::Missing) => Started::No("COPY_MISSING"),
        Err(Distrust::Changed) => Started::No("CARTRIDGE_CHANGED"),
    }
}

fn movie(data: &Path, root: &Root, copy: &Installed) -> Started {
    let Some((file, kind)) = film(&root.path, &copy.relative_path) else {
        return Started::No("COPY_MISSING");
    };
    match player(data) {
        Ok(Some(player)) => player.run(&player.film(&file)),
        Ok(None) if kind == Film::File => match desktop::open_file(&file) {
            Ok(()) => Started::HandedOff,
            Err(_) => Started::No("NO_PLAYER"),
        },
        Ok(None) | Err(_) => Started::No("NO_PLAYER"),
    }
}

fn disc(data: &Path, drives: &Drives, copy: &Installed) -> Started {
    let Some(film) = discs::find(drives, &copy.external_id) else {
        return Started::No("NO_DISC");
    };
    match player(data) {
        // Another player may have its own ways to open it.
        Ok(Some(player)) if player.is_ours && protected::is_locked(data, film.kind, &film.path) => {
            Started::No(match film.kind {
                DiscKind::Dvd => "PROTECTED_DVD",
                DiscKind::Bluray => "PROTECTED_BLURAY",
            })
        }
        Ok(Some(player)) => player.run(&player.disc(&film.path, &film.device)),
        Ok(None) | Err(_) => Started::No("NO_PLAYER"),
    }
}

/// The owner's film player, in `player.json`. It keeps its own place in each film, and its own menus.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Player {
    program: PathBuf,
    /// `{film}` stands for the file, or for the folder with a copy of a disc.
    #[serde(default = "just_the_film")]
    arguments: Vec<String>,
    /// For a disc in a drive, when that needs others. `{drive}` stands for the drive.
    disc_arguments: Option<Vec<String>>,
    /// It never hands the film to a window that is open already, so its end is the end of the film.
    #[serde(skip)]
    stays: bool,
    /// VLC as it comes with our own system.
    #[serde(skip)]
    is_ours: bool,
    /// What it finds in its environment.
    #[serde(skip)]
    environment: Vec<(&'static str, OsString)>,
    /// A file for what it says.
    #[serde(skip)]
    says: Option<PathBuf>,
}

const FILM: &str = "{film}";
const DRIVE: &str = "{drive}";
/// Stands for the address that VLC wants for a disc or its copy, and for a film just its file.
const VLC_ADDRESS: &str = "{address}";
#[cfg(not(target_os = "macos"))]
const VLC: [&str; 4] = [
    "--fullscreen",
    "--play-and-exit",
    // The owner can ask VLC to use one window for everything.
    "--no-one-instance",
    VLC_ADDRESS,
];
/// VLC refuses to start with an option that it doesn't know, and it has none for this here.
#[cfg(target_os = "macos")]
const VLC: [&str; 3] = ["--fullscreen", "--play-and-exit", VLC_ADDRESS];

fn just_the_film() -> Vec<String> {
    vec![FILM.into()]
}

impl Player {
    fn run(&self, program: &Program) -> Started {
        let shortest = if self.stays { Duration::ZERO } else { TOO_SOON };
        #[cfg(target_os = "linux")]
        if self.is_ours
            && let Some(remote) = FilmRemote::new()
            && let Arguments::List(list) = &program.arguments
        {
            // What has no address of its own is a single file.
            let has_menu = list.last().is_some_and(|film| !Path::new(film).is_file());
            let all = remote.arguments().into_iter().map(Into::into);
            let program = Program {
                arguments: Arguments::List(all.chain(list.iter().cloned()).collect()),
                ..program.clone()
            };
            let (end, says) = (remote.end(), program.says.clone());
            let started = run_until(&program, shortest, None, move || {
                end();
                could_not_open(&says?).then_some("FILM_UNREADABLE")
            });
            if matches!(started, Started::Running(_)) {
                remote.follow(has_menu);
            }
            return started;
        }
        run_for(program, shortest, None)
    }

    fn film(&self, film: &Path) -> Program {
        self.program(&self.arguments, film, "")
    }

    fn disc(&self, folder: &Path, drive: &str) -> Program {
        let arguments = self.disc_arguments.as_ref().unwrap_or(&self.arguments);
        self.program(arguments, folder, drive)
    }

    fn program(&self, arguments: &[String], film: &Path, drive: &str) -> Program {
        let film = &with_own_slashes(film);
        let arguments = arguments.iter().map(|argument| match argument.as_str() {
            // Not every path is text.
            FILM => film.into(),
            VLC_ADDRESS => vlc_address(film),
            other => other
                .replace(FILM, &film.to_string_lossy())
                .replace(DRIVE, drive)
                .into(),
        });
        Program {
            folder: self.program.parent().unwrap_or(Path::new("")).into(),
            path: self.program.clone(),
            arguments: Arguments::List(arguments.collect()),
            environment: self.environment.clone(),
            says: self.says.clone(),
        }
    }
}

/// The library writes `/` everywhere. VLC on Windows shows an empty window for a file with one in its path.
fn with_own_slashes(path: &Path) -> PathBuf {
    if cfg!(windows) {
        path.components().collect()
    } else {
        path.into()
    }
}

/// See <https://wiki.videolan.org/Media_resource_locator/>.
fn vlc_address(film: &Path) -> OsString {
    let kind = if film.join("VIDEO_TS").is_dir() {
        "dvd"
    } else if film.join("BDMV").is_dir() {
        "bluray"
    } else {
        return film.into();
    };
    if cfg!(windows) {
        let film = film.to_string_lossy().replace('\\', "/");
        return format!("{kind}:///{film}").into();
    }
    // The path starts with the third slash.
    let mut address = OsString::from(format!("{kind}://"));
    address.push(film);
    address
}

fn player_environment(data: &Path) -> Vec<(&'static str, OsString)> {
    let mut all = protected::environment(data);
    // `could_not_open` reads what it says.
    all.push(("LC_MESSAGES", "C.UTF-8".into()));
    all
}

/// VLC ends well even if it showed nothing. Later lines can be about anything else in the film.
#[cfg(target_os = "linux")]
fn could_not_open(says: &Path) -> bool {
    std::fs::read(says)
        .is_ok_and(|text| String::from_utf8_lossy(&text).contains("VLC is unable to open the MRL"))
}

/// `None` when a file opens in the program that this computer uses for its kind.
pub fn player(data: &Path) -> std::io::Result<Option<Player>> {
    let player = match film_player(data)? {
        FilmPlayer::System => return Ok(None),
        // An update of PowerDVD can move it, so it is looked up each time.
        FilmPlayer::PowerDvd => Player {
            program: power_dvd().ok_or(ErrorKind::NotFound)?,
            arguments: just_the_film(),
            disc_arguments: None,
            stays: false,
            is_ours: false,
            environment: Vec::new(),
            says: None,
        },
        // It closes when the film is over, so that the TV app comes back.
        FilmPlayer::Vlc => Player {
            program: vlc().ok_or(ErrorKind::NotFound)?,
            arguments: if brings_vlc() {
                // Its first question is for a mouse, and the title is on the TV already.
                let ours = [
                    "--no-qt-privacy-ask",
                    "--no-video-title-show",
                    // Nobody has a mouse for its error messages. Media Center says that something is wrong.
                    "--no-interact",
                    // Back on a remote is Escape, which would only shrink the film.
                    "--key-leave-fullscreen=",
                    "--key-disc-menu=Esc\tMenu",
                ];
                ours.into_iter().chain(VLC).map(Into::into).collect()
            } else {
                VLC.map(Into::into).into()
            },
            disc_arguments: None,
            stays: cfg!(not(target_os = "macos")),
            is_ours: brings_vlc(),
            environment: player_environment(data),
            says: brings_vlc().then(|| data.with_file_name("last-film.txt")),
        },
        FilmPlayer::Own => serde_json::from_slice(&std::fs::read(data.join("player.json"))?)?,
    };
    if !player.program.is_file() {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(Some(player))
}

/// A program that ends before `shortest` may have handed over to another one. With `trouble`, it never does
/// that, and that is what to call it when it fails right away.
fn run_for(program: &Program, shortest: Duration, trouble: Option<&'static str>) -> Started {
    run_until(program, shortest, trouble, || None)
}

/// Also calls `over` once it has ended, which can know that it failed, and why.
fn run_until(
    program: &Program,
    shortest: Duration,
    trouble: Option<&'static str>,
    over: impl FnOnce() -> Option<&'static str> + Send + 'static,
) -> Started {
    let mut child = match desktop::start(program) {
        Ok(child) => child,
        Err(error) if desktop::needs_administrator(&error) => {
            return Started::No("NEEDS_ADMINISTRATOR");
        }
        Err(error) if error.kind() == ErrorKind::NotFound => return Started::No("COPY_MISSING"),
        Err(_) => return Started::No("DID_NOT_START"),
    };
    let began = Instant::now();
    let (tell, end) = tokio::sync::oneshot::channel();
    // A thread of its own, because a game can run for days.
    std::thread::spawn(move || {
        let status = child.wait();
        let known = over();
        let (time, failed) = (
            began.elapsed(),
            status.as_ref().is_ok_and(|how| !how.success()),
        );
        let end = match trouble {
            _ if let Some(code) = known => End::Failed(code),
            Some(code) if failed && time < RIGHT_AWAY => End::Failed(code),
            _ if status.is_ok() && time >= shortest => End::Over,
            _ => End::Unclear,
        };
        // Nobody listens once this service closes.
        let _ = tell.send(end);
    });
    Started::Running(end)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// A sample folder with one game in it, whose program is this test program.
    fn sample(name: &str, category: &str) -> (Root, Installed) {
        let name = format!("shelf-play-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(path.join("Steel/bin")).unwrap();
        fs::copy(
            std::env::current_exe().unwrap(),
            path.join("Steel/bin/steel.bin"),
        )
        .unwrap();
        let info = serde_json::json!({"gameId": "21", "name": "Steel", "playTasks": [
            {"type": "URLTask", "link": "https://example.com"},
            {"isPrimary": true, "type": "FileTask", "category": category,
             "path": "bin\\steel.bin", "workingDir": "bin",
             "arguments": "--exact launcher::tests::plays --ignored"},
        ]});
        fs::write(path.join("Steel/goggame-21.info"), info.to_string()).unwrap();
        let root = Root {
            name: "games".into(),
            path,
            contents: Contents::Gog,
        };
        let copy = Installed {
            provider: Provider::Gog,
            external_id: "21".into(),
            root_ref: "games".into(),
            relative_path: "Steel".into(),
            cartridge: None,
        };
        (root, copy)
    }

    /// Linux does not start a program that is open for writing. While another test starts something, that
    /// program holds the copy open for a moment, too.
    fn start(root: &Root, copy: &Installed) -> Started {
        for _ in 0..100 {
            match gog(Path::new("data"), root, copy) {
                Started::No("DID_NOT_START") => std::thread::sleep(Duration::from_millis(10)),
                other => return other,
            }
        }
        panic!("it did not start")
    }

    #[tokio::test]
    async fn a_gog_game_starts_in_its_own_folder_and_tells_when_it_ends() {
        let (root, copy) = sample("game", "game");
        let Started::Running(end) = start(&root, &copy) else {
            panic!("it is not known when it ends");
        };
        // Far too soon for a game.
        assert_eq!(end.await, Ok(End::Unclear));
        assert!(root.path.join("Steel/bin/played").exists());

        fs::remove_file(root.path.join("Steel/bin/steel.bin")).unwrap();
        assert!(matches!(
            gog(Path::new("data"), &root, &copy),
            Started::No("COPY_MISSING")
        ));
        fs::remove_dir_all(&root.path).unwrap();
        assert!(matches!(
            gog(Path::new("data"), &root, &copy),
            Started::No("COPY_MISSING")
        ));
        assert!(matches!(steam(&root, &copy), Started::No("COPY_MISSING")));
    }

    #[test]
    fn a_launcher_hands_the_game_over() {
        let (root, copy) = sample("launcher", "launcher");
        assert!(matches!(start(&root, &copy), Started::HandedOff));
        while !root.path.join("Steel/bin/played").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Windows keeps the file of a running program.
        let _ = fs::remove_dir_all(&root.path);
    }

    #[tokio::test]
    async fn a_film_opens_in_the_chosen_player() {
        let data = std::env::temp_dir().join(format!("shelf-play-film-{}", std::process::id()));
        let folder = data.join("films/Harbor/VIDEO_TS");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("VIDEO_TS.IFO"), "").unwrap();
        let root = Root {
            name: "films".into(),
            path: data.join("films"),
            contents: Contents::Movies,
        };
        let copy = Installed {
            provider: Provider::File,
            external_id: "films/Harbor".into(),
            root_ref: "films".into(),
            relative_path: "Harbor".into(),
            cartridge: None,
        };
        // No program opens a folder by itself.
        assert!(matches!(
            movie(&data, &root, &copy),
            Started::No("NO_PLAYER")
        ));

        let program = data.join("player.exe");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let chosen = serde_json::json!({"program": program, "arguments":
            ["--exact", "launcher::tests::plays", "--ignored", "--skip", "{film}"]});
        fs::write(data.join("player.json"), chosen.to_string()).unwrap();
        let Started::Running(end) = movie(&data, &root, &copy) else {
            panic!("it did not start");
        };
        // The owner's own player may hand the film over, and this one ends at once.
        assert_eq!(end.await, Ok(End::Unclear));
        let film = fs::read_to_string(data.join("played")).unwrap();
        assert_eq!(Path::new(&film), root.path.join("Harbor"));

        let mut stays: Player = serde_json::from_value(chosen).unwrap();
        stays.stays = true;
        let Started::Running(end) = stays.run(&stays.film(&root.path)) else {
            panic!("it did not start");
        };
        assert_eq!(end.await, Ok(End::Over));

        // umu that can't get Proton.
        if cfg!(unix) {
            let fails = Program {
                path: "/bin/sh".into(),
                folder: root.path.clone(),
                arguments: Arguments::List(vec!["-c".into(), "echo no internet; exit 1".into()]),
                environment: Vec::new(),
                says: Some(data.join("said")),
            };
            let Started::Running(end) = run_for(&fails, TOO_SOON, Some(NO_PROTON)) else {
                panic!("it did not start");
            };
            assert_eq!(end.await, Ok(End::Failed(NO_PROTON)));
            let said = fs::read_to_string(data.join("said")).unwrap();
            assert_eq!(said, "no internet\n");
        }

        fs::remove_file(&program).unwrap();
        assert!(matches!(
            movie(&data, &root, &copy),
            Started::No("NO_PLAYER")
        ));
        fs::remove_dir_all(&data).unwrap();
        assert!(matches!(
            movie(&data, &root, &copy),
            Started::No("COPY_MISSING")
        ));
    }

    #[test]
    fn a_disc_can_need_other_arguments() {
        let list = |chosen: serde_json::Value| {
            let player: Player = serde_json::from_value(chosen).unwrap();
            let Arguments::List(list) = player.disc(Path::new("E:/"), "E:").arguments else {
                panic!("a list was given");
            };
            list
        };
        let drive = if cfg!(windows) { "E:\\" } else { "E:/" };
        assert_eq!(list(serde_json::json!({"program": "player"})), [drive]);
        let own = serde_json::json!({"program": "player", "arguments": ["{film}"],
            "discArguments": ["dvd:///{drive}/", "{film}"]});
        assert_eq!(list(own), ["dvd:///E:/", drive]);
    }

    #[test]
    fn vlc_gets_an_address_for_a_disc_and_a_path_for_a_file() {
        let name = format!("shelf-play-vlc-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("dvd/VIDEO_TS")).unwrap();
        fs::create_dir_all(folder.join("bluray/BDMV")).unwrap();
        for kind in ["dvd", "bluray"] {
            let film = folder.join(kind);
            let start = if cfg!(windows) { "///" } else { "//" };
            let path = film.display().to_string().replace('\\', "/");
            let expected = format!("{kind}:{start}{path}");
            assert_eq!(vlc_address(&film), OsString::from(expected));
        }
        let file = folder.join("film.mkv");
        assert_eq!(vlc_address(&file), file.as_os_str());
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_player_gets_no_mixed_slashes() {
        let vlc = Player {
            program: "vlc.exe".into(),
            arguments: vec![VLC_ADDRESS.into(), FILM.into()],
            disc_arguments: None,
            stays: true,
            is_ours: false,
            environment: Vec::new(),
            says: None,
        };
        let film = Path::new("C:/Films").join("Harbor (2001)/Harbor.mp4");
        let Arguments::List(list) = vlc.film(&film).arguments else {
            panic!("a list was given");
        };
        assert_eq!(list, [r"C:\Films\Harbor (2001)\Harbor.mp4"; 2]);
    }

    #[test]
    #[ignore = "the tests above start it"]
    fn plays() {
        let last = std::env::args().next_back().unwrap();
        fs::write("played", last).unwrap();
    }
}
