//! What works on this computer, and why the rest does not. Reading the library never depends on
//! any of this.

use std::path::Path;

use contracts::{Capability, CapabilityReport, Status};
use local_games::Contents;

use crate::home;
use crate::roots::{Root, read_roots};

/// What was found on this computer.
struct Found<'a> {
    system: &'a str,
    roots: Result<Vec<Root>, String>,
    /// Whether games can be started at all.
    launcher: bool,
    home: bool,
}

pub fn report(data: &Path, launcher: bool) -> CapabilityReport {
    let found = Found {
        system: std::env::consts::OS,
        roots: read_roots(data).map_err(|error| error.to_string()),
        launcher,
        home: home::is_set_up(data),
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
        let (status, reason) = match &found.roots {
            Err(error) => (NeedsSetup, format!("roots.json can't be read: {error}.")),
            Ok(roots) => {
                let mut mine = roots
                    .iter()
                    .filter(|root| match root.contents {
                        Contents::Steam => steam,
                        Contents::Gog => !steam,
                        Contents::Manual(_) => false,
                    })
                    .peekable();
                if mine.peek().is_none() {
                    let reason = format!("No {store} folder is listed in roots.json.");
                    (NeedsSetup, reason)
                } else if let Some(gone) = mine.find(|root| !is_there(root)) {
                    let reason = format!("The folder {:?} is not connected.", gone.name);
                    (Unavailable, reason)
                } else {
                    (Available, String::new())
                }
            }
        };
        let label = format!("Find installed {store} games");
        add(&format!("find.{id}"), &label, status, &reason);

        let label = format!("Start {store} games");
        // The GOG folders that are recognized hold games for Windows.
        let (status, reason) = if !steam && found.system != "windows" {
            let reason = "The GOG games that are found are made for Windows.";
            (Unsupported, reason.into())
        } else if !found.launcher {
            let reason = "Starting games is not set up on this computer yet.";
            (NeedsSetup, reason.into())
        } else {
            (status, reason)
        };
        add(&format!("play.{id}"), &label, status, &reason);
    }
    let home = if found.home { Available } else { NeedsSetup };
    let reason = "Open the TV app once by hand.";
    add("home.command", "Bring back the TV app", home, reason);
    let reason = "Let the remote's software run the Home command.";
    add(
        "home.button",
        "Home button of the remote",
        NeedsSetup,
        reason,
    );
    for (id, label) in [
        ("play.movies", "Play movie files"),
        ("play.disc", "Play discs"),
        ("backup.disc", "Back up discs"),
        ("cartridge.read", "Read cartridges"),
    ] {
        add(id, label, Unsupported, "This version can't do that yet.");
    }
    CapabilityReport {
        system: found.system.into(),
        capabilities,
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
                    launcher: true,
                    home: true,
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
            launcher: true,
            home: false,
        };
        let report = describe(&found, |_| false);
        assert_eq!(status(&report, "play.gog"), Status::Unavailable);
        found.roots = Err("a comma is missing".into());
        let report = describe(&found, |_| true);
        assert_eq!(status(&report, "find.gog"), Status::NeedsSetup);
        assert_eq!(status(&report, "library.browse"), Status::Available);
    }
}
