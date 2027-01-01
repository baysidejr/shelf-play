//! Which program a GOG installer says to start.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{game_infos, inside, read};

/// How to start an installed game. The paths are below the approved folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayTask {
    pub program: PathBuf,
    pub folder: PathBuf,
    /// One line, as Windows programs take it.
    pub arguments: String,
    /// It opens another program and ends while the game goes on.
    pub is_launcher: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CannotPlay {
    /// The game or its program is not there.
    Missing,
    /// The game does not say how it starts, or names something outside its folder.
    Unclear,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tasks {
    game_id: String,
    #[serde(default)]
    play_tasks: Vec<Task>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Task {
    is_primary: bool,
    r#type: String,
    category: String,
    path: String,
    working_dir: String,
    arguments: String,
}

/// Windows doesn't care about capital letters, so a game may write a path in another way than it is on the
/// disk. Linux does care.
fn as_on_disk(folder: &Path, path: &str) -> String {
    let mut found = String::new();
    for part in path.split('/') {
        let here = folder.join(&found);
        let same = |name: &String| name.to_lowercase() == part.to_lowercase();
        let other = || {
            let names = here.read_dir().ok()?.flatten();
            let mut names = names.filter_map(|entry| entry.file_name().into_string().ok());
            names.find(same)
        };
        let name = match here.join(part).exists() {
            true => None,
            false => other(),
        };
        if !found.is_empty() {
            found.push('/');
        }
        found.push_str(name.as_deref().unwrap_or(part));
    }
    found
}

/// Reads the main task of the game in `relative`, which is below the approved folder `root`.
pub fn gog_task(root: &Path, relative: &str, game: &str) -> Result<PlayTask, CannotPlay> {
    let real = root.canonicalize().map_err(|_| CannotPlay::Missing)?;
    let folder = inside(&real, relative).ok_or(CannotPlay::Missing)?;
    let files = game_infos(&folder).map_err(|error| match error.kind() {
        ErrorKind::NotFound => CannotPlay::Missing,
        _ => CannotPlay::Unclear,
    })?;
    let task = files
        .iter()
        .filter_map(|file| {
            let text = read(file).ok()?;
            serde_json::from_str::<Tasks>(text.trim_start_matches('\u{feff}')).ok()
        })
        .find(|tasks| tasks.game_id == game)
        .and_then(|tasks| tasks.play_tasks.into_iter().find(|task| task.is_primary))
        .filter(|task| task.r#type == "FileTask")
        .ok_or(CannotPlay::Unclear)?;

    // The real paths only prove that nothing leads out of the game's folder. Older games cannot
    // read the form that Windows gives those, so the plain ones are used.
    let below = |path: &str| {
        let path = path.replace('\\', "/");
        let path = path.trim_end_matches('/');
        if path.is_empty() {
            return Ok((folder.clone(), root.join(relative)));
        }
        if !domain::is_contained(path) {
            return Err(CannotPlay::Unclear);
        }
        let path = &as_on_disk(&folder, path);
        let found = inside(&folder, path).ok_or(CannotPlay::Missing)?;
        Ok((found, root.join(relative).join(path)))
    };
    let (found, program) = below(&task.path)?;
    if !found.is_file() {
        return Err(CannotPlay::Missing);
    }
    Ok(PlayTask {
        program,
        folder: below(&task.working_dir)?.1,
        arguments: task.arguments,
        is_launcher: task.category == "launcher",
    })
}
