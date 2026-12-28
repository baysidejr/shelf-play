//! The folders that the owner approved, in `roots.json`. Only this file holds their paths.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use domain::Provider;
use library::{Library, LibraryError, Outcome};
use local_games::{Contents, Seen, scan};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// Small enough that a button press never waits long for a scan.
const AT_ONCE: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Root {
    /// What the library calls it. Stays the same if the drive gets another letter.
    pub name: String,
    pub path: PathBuf,
    pub contents: Contents,
}

pub fn read_roots(data: &Path) -> std::io::Result<Vec<Root>> {
    let text = match std::fs::read(data.join("roots.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        text => text?,
    };
    let roots: Vec<Root> = serde_json::from_slice(&text)?;
    let mut names = BTreeSet::new();
    match roots.iter().find(|root| !names.insert(&root.name)) {
        // They would take turns removing each other's games.
        Some(root) => Err(Error::new(
            ErrorKind::InvalidData,
            format!("roots.json has two folders called {:?}", root.name),
        )),
        None => Ok(roots),
    }
}

pub async fn look_for_games(library: &Mutex<Library>, root: Root) -> Result<(), LibraryError> {
    let Root {
        name,
        path,
        contents,
    } = root;
    let mut current = library.lock().await.begin_scan(&name).await?;
    // A sleeping drive can take seconds, and nothing waits for it.
    let seen = tokio::task::spawn_blocking(move || scan(&path, &contents))
        .await
        .map_err(Error::other)?;
    let Seen::Games {
        mut found,
        complete,
    } = seen
    else {
        return library.lock().await.root_gone(&name).await;
    };
    for film in found
        .iter_mut()
        .filter(|item| item.provider == Provider::File)
    {
        film.external_id = format!("{name}/{}", film.external_id);
    }
    for part in found.chunks(AT_ONCE) {
        if library.lock().await.record(&mut current, part).await? == Outcome::Stale {
            return Ok(());
        }
    }
    if complete {
        library.lock().await.finish_scan(current).await?;
    }
    Ok(())
}
