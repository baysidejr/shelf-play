//! What works on this computer, and why the rest does not. Reading the library never depends on
//! any of this.

use std::path::Path;

use contracts::{Capability, CapabilityReport, Status};
use local_games::Contents;

use crate::home;
use crate::launcher::player;
use crate::makemkv::makemkv;
use crate::proton::umu;
use crate::roots::{Root, read_roots};

/// What there is for discs.
#[derive(Clone, Copy, Default)]
pub struct Discs {
    pub drive: bool,
    pub player: bool,
    pub makemkv: bool,
}

/// What the running service knows.
#[derive(Clone, Copy)]
pub struct Now {
    /// Whether it hears the remote's Home button.
    pub button: bool,
    pub drive: bool,
    /// Whether the program for the tag reader answers.
    pub reader: bool,
    /// Whether The Movie Database gives covers, and why not.
    pub covers: (Status, &'static str),
    /// Whether the program that shows the stores' own pages is there.
    pub store_window: bool,
    /// Whether the program that gets GOG games is there.
    pub gogdl: bool,
    /// Whether this is our own system.
    pub is_ours: bool,
}

/// What was found on this computer.
struct Found<'a> {
    system: &'a str,
    roots: Result<Vec<Root>, String>,
    /// False when the owner chose a player that is not there.
    player: bool,
    home: bool,
    discs: Discs,
    /// Whether this service hears the remote's Home button.
    button: bool,
    reader: bool,
    covers: (Status, &'static str),
    store_window: bool,
    gogdl: bool,
    /// Whether games for Windows start here.
    windows_games: bool,
    /// Whether this is our own system.
    is_ours: bool,
}

pub fn report(data: &Path, now: Now) -> CapabilityReport {
    let found = Found {
        system: std::env::consts::OS,
        roots: read_roots(data).map_err(|error| error.to_string()),
        player: player(data).is_ok(),
        home: home::is_set_up(data),
        discs: Discs {
            drive: now.drive,
            player: matches!(player(data), Ok(Some(_))),
            makemkv: matches!(makemkv(data), Ok(Some(_))),
        },
        button: now.button,
        reader: now.reader,
        covers: now.covers,
        store_window: now.store_window,
        gogdl: now.gogdl,
        windows_games: cfg!(windows) || umu().is_some(),
        is_ours: now.is_ours,
    };
    describe(&found, |root| root.path.is_dir())
}

fn describe(found: &Found, is_there: impl Fn(&Root) -> bool) -> CapabilityReport {
    use Status::{Available, NeedsSetup, Unavailable, Unsupported};
    let mut capabilities = Vec::new();
    let mut add = |id: &str, label: &str, status: Status, reason: &str| {
        capabilities.push(Capability {
            id: id.into(),
            label: label.into(),
            status,
            reason: (status != Available).then(|| reason.into()),
        });
    };

    add("library.browse", "Browse the library", Available, "");
    add("history.read", "Read game histories", Available, "");
    for (store, steam) in [("GOG", false), ("Steam", true)] {
        let id = store.to_lowercase();
        let contents = if steam {
            Contents::Steam
        } else {
            Contents::Gog
        };
        let (status, reason) = folders(found, &contents, store, &is_there);
        let label = format!("Find installed {store} games");
        add(&format!("find.{id}"), &label, status, &reason);

        let label = format!("Start {store} games");
        // The GOG folders that are recognized hold games for Windows.
        let (status, reason) = if !steam && !found.windows_games {
            let reason = "GOG games are made for Windows. On Linux, umu-launcher starts them.";
            (Unsupported, reason.into())
        } else {
            (status, reason)
        };
        add(&format!("play.{id}"), &label, status, &reason);
    }
    let status = if found.gogdl { Available } else { Unsupported };
    let reason = match found.system {
        "linux" => "The program gogdl is missing. The Media Center system brings it along.",
        _ => "GOG Galaxy installs them on this system.",
    };
    add("install.gog", "Install GOG games", status, reason);
    let (status, reason) = folders(found, &Contents::Movies, "movie", &is_there);
    add("find.movies", "Find movies", status, &reason);
    let (status, reason) = match (status, found.player) {
        (Available, false) => (
            NeedsSetup,
            "The chosen player is not there. Settings changes it.".into(),
        ),
        _ => (status, reason),
    };
    add("play.movies", "Play movies", status, &reason);
    let (status, reason) = found.covers;
    add("find.covers", "Find missing film covers", status, reason);
    add(
        "store.browse",
        "Look around in GOG and Steam",
        Available,
        "",
    );
    let buy = if found.store_window {
        Available
    } else {
        Unsupported
    };
    let reason = "The program for the stores is missing. Install this version again.";
    add("store.buy", "Buy in GOG and Steam", buy, reason);
    let home = if found.home { Available } else { NeedsSetup };
    let reason = "Open the TV app once by hand.";
    add("home.command", "Bring back the TV app", home, reason);
    let button = if found.button { Available } else { NeedsSetup };
    let reason = "Let the remote's software run the Home command.";
    add("home.button", "Home button of the remote", button, reason);
    let reason = "Drives can't be told apart on this system yet.";
    let cartridges = match found.system {
        "windows" | "linux" => Available,
        _ => Unsupported,
    };
    add("cartridge.read", "Read cartridges", cartridges, reason);
    let (status, reason) = match found.discs {
        _ if found.system == "macos" => (
            Unsupported,
            "Disc drives can't be found on this system yet.",
        ),
        Discs { drive: false, .. } => (Unavailable, "No disc drive is connected."),
        Discs { player: false, .. } => (
            NeedsSetup,
            "Choose a player that can open discs in Settings, under Film player.",
        ),
        _ => (Available, ""),
    };
    add("play.disc", "Play discs", status, reason);
    let (status, reason) = match found.discs {
        _ if found.system == "macos" => (
            Unsupported,
            "Disc drives can't be found on this system yet.",
        ),
        Discs { makemkv: false, .. } if found.is_ours => (
            NeedsSetup,
            "Turn on Protected Blu-rays in Settings, under Film player. That brings MakeMKV, which saves discs.",
        ),
        Discs { makemkv: false, .. } => (NeedsSetup, "Install MakeMKV."),
        Discs { drive: false, .. } => (Unavailable, "No disc drive is connected."),
        _ if folders(found, &Contents::Movies, "movie", &is_there).0 != Available => (
            NeedsSetup,
            "Discs are saved in a film folder. Add one in Settings, under Games and films.",
        ),
        _ => (Available, ""),
    };
    add("backup.disc", "Save discs", status, reason);
    let (status, reason) = match found.reader {
        true => (Available, ""),
        false => (NeedsSetup, "Zaparoo is not running on this computer."),
    };
    add("start.tag", "Start titles with tags", status, reason);
    CapabilityReport {
        system: found.system.into(),
        capabilities,
    }
}

/// Whether the folders for one kind of contents can be read. `name` is what the owner calls it.
fn folders(
    found: &Found,
    contents: &Contents,
    name: &str,
    is_there: impl Fn(&Root) -> bool,
) -> (Status, String) {
    let roots = match &found.roots {
        Ok(roots) => roots,
        Err(error) => {
            return (
                Status::NeedsSetup,
                format!("roots.json can't be read: {error}."),
            );
        }
    };
    let mut mine = roots
        .iter()
        .filter(|root| root.contents == *contents)
        .peekable();
    if mine.peek().is_none() {
        let reason = format!("Add a {name} folder in Settings, under Games and films.");
        return (Status::NeedsSetup, reason);
    }
    match mine.find(|root| !is_there(root)) {
        Some(gone) => {
            let reason = format!("The folder {:?} is not connected.", gone.name);
            (Status::Unavailable, reason)
        }
        None => (Status::Available, String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str, contents: Contents) -> Root {
        Root {
            name: name.into(),
            path: name.into(),
            contents,
        }
    }

    fn status(report: &CapabilityReport, id: &str) -> Status {
        let mut all = report.capabilities.iter();
        all.find(|one| one.id == id).unwrap().status
    }

    /// AC-27.
    #[test]
    fn every_system_says_why_something_does_not_work() {
        for system in ["windows", "linux", "macos"] {
            for (missing, other) in [("gog", "steam"), ("steam", "gog")] {
                let kept = match other {
                    "steam" => Contents::Steam,
                    _ => Contents::Gog,
                };
                let found = Found {
                    system,
                    roots: Ok(vec![root(other, kept)]),
                    player: true,
                    home: true,
                    discs: Discs::default(),
                    button: true,
                    reader: true,
                    covers: (Status::Available, ""),
                    store_window: true,
                    gogdl: system == "linux",
                    windows_games: system == "windows",
                    is_ours: false,
                };
                let report = describe(&found, |_| true);
                assert_eq!(report.system, system);
                assert_eq!(status(&report, "library.browse"), Status::Available);
                assert_eq!(status(&report, "history.read"), Status::Available);
                let found = status(&report, &format!("find.{missing}"));
                assert_eq!(found, Status::NeedsSetup);
                let found = status(&report, &format!("find.{other}"));
                assert_eq!(found, Status::Available);
                for one in &report.capabilities {
                    assert_eq!(one.reason.is_none(), one.status == Status::Available);
                }
            }
        }
    }

    #[test]
    fn a_missing_drive_and_a_broken_list_are_told_apart() {
        let mut found = Found {
            system: "windows",
            roots: Ok(vec![root("games", Contents::Gog)]),
            player: false,
            home: false,
            discs: Discs::default(),
            button: false,
            reader: false,
            covers: (Status::NeedsSetup, "There is no key."),
            store_window: false,
            gogdl: false,
            windows_games: true,
            is_ours: true,
        };
        let report = describe(&found, |_| false);
        assert_eq!(status(&report, "play.gog"), Status::Unavailable);
        found.roots = Ok(vec![root("films", Contents::Movies)]);
        let report = describe(&found, |_| true);
        assert_eq!(status(&report, "find.movies"), Status::Available);
        assert_eq!(status(&report, "play.movies"), Status::NeedsSetup);
        found.roots = Err("a comma is missing".into());
        let report = describe(&found, |_| true);
        assert_eq!(status(&report, "find.gog"), Status::NeedsSetup);
        assert_eq!(status(&report, "library.browse"), Status::Available);
    }
}
