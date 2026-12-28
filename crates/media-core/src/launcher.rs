//! Starts a copy on this computer: GOG games directly, and Steam games through the Steam client.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use broker::{End, Launcher, Started};
use desktop::Program;
use domain::Provider;
use library::Installed;
use local_games::{CannotPlay, Contents, Seen, gog_task, scan};

use crate::roots::{Root, read_roots};

/// A program that ends sooner may have opened the real game, or crashed.
const TOO_SOON: Duration = Duration::from_secs(20);

pub struct ThisComputer {
    data: PathBuf,
}

impl ThisComputer {
    pub fn new(data: &Path) -> Self {
        Self { data: data.into() }
    }
}

impl Launcher for ThisComputer {
    async fn start(&self, copy: &Installed) -> Started {
        let (data, copy) = (self.data.clone(), copy.clone());
        // A sleeping drive can take seconds.
        tokio::task::spawn_blocking(move || start(&data, &copy))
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
        Provider::Gog if !cfg!(windows) => Started::No("WRONG_SYSTEM"),
        Provider::Gog if root.contents == Contents::Gog => gog(&root, copy),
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

fn gog(root: &Root, copy: &Installed) -> Started {
    let task = match gog_task(&root.path, &copy.relative_path, &copy.external_id) {
        Ok(task) => task,
        Err(CannotPlay::Missing) => return Started::No("COPY_MISSING"),
        Err(CannotPlay::Unclear) => return Started::No("NOT_SUPPORTED"),
    };
    let program = Program {
        path: task.program,
        folder: task.folder,
        arguments: task.arguments,
    };
    let mut child = match desktop::start(&program) {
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
        let known = child.wait().is_ok() && began.elapsed() >= TOO_SOON;
        // Nobody listens once this service closes.
        let _ = tell.send(if known { End::Over } else { End::Unclear });
    });
    if task.is_launcher {
        return Started::HandedOff;
    }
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
            path.join("Steel/bin/steel.exe"),
        )
        .unwrap();
        let info = serde_json::json!({"gameId": "21", "name": "Steel", "playTasks": [
            {"type": "URLTask", "link": "https://example.com"},
            {"isPrimary": true, "type": "FileTask", "category": category,
             "path": "bin\\steel.exe", "workingDir": "bin",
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
        };
        (root, copy)
    }

    #[tokio::test]
    async fn a_gog_game_starts_in_its_own_folder_and_tells_when_it_ends() {
        let (root, copy) = sample("game", "game");
        let Started::Running(end) = gog(&root, &copy) else {
            panic!("it did not start");
        };
        // Far too soon for a game.
        assert_eq!(end.await, Ok(End::Unclear));
        assert!(root.path.join("Steel/bin/played").exists());

        fs::remove_file(root.path.join("Steel/bin/steel.exe")).unwrap();
        assert!(matches!(gog(&root, &copy), Started::No("COPY_MISSING")));
        fs::remove_dir_all(&root.path).unwrap();
        assert!(matches!(gog(&root, &copy), Started::No("COPY_MISSING")));
        assert!(matches!(steam(&root, &copy), Started::No("COPY_MISSING")));
    }

    #[test]
    fn a_launcher_hands_the_game_over() {
        let (root, copy) = sample("launcher", "launcher");
        assert!(matches!(gog(&root, &copy), Started::HandedOff));
        while !root.path.join("Steel/bin/played").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Windows keeps the file of a running program.
        let _ = fs::remove_dir_all(&root.path);
    }

    #[test]
    #[ignore = "the tests above start it"]
    fn plays() {
        fs::write("played", "").unwrap();
    }
}
