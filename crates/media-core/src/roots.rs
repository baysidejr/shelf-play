//! The folders that the owner approved, in `roots.json`. Only this file holds their paths.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use domain::{Found, Provider};
use library::{Library, LibraryError, Outcome};
use local_games::{Contents, Seen, scan};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::pictures::PictureFinder;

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

impl Root {
    /// What the library calls a copy that was found here. Two folders can hold a film with the same path.
    pub fn external_id(&self, copy: &Found) -> String {
        match copy.provider {
            Provider::File => format!("{}/{}", self.name, copy.external_id),
            _ => copy.external_id.clone(),
        }
    }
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

pub async fn look_for_games(
    library: &Mutex<Library>,
    root: Root,
    pictures: &mut PictureFinder,
) -> Result<(), LibraryError> {
    let name = &root.name;
    let mut current = library.lock().await.begin_scan(name).await?;
    // A sleeping drive can take seconds, and nothing waits for it.
    let (path, contents) = (root.path.clone(), root.contents.clone());
    let seen = tokio::task::spawn_blocking(move || scan(&path, &contents))
        .await
        .map_err(Error::other)?;
    let Seen::Games { found, complete } = seen else {
        return library.lock().await.root_gone(name).await;
    };
    let named: Vec<Found> = found
        .iter()
        .map(|copy| Found {
            external_id: root.external_id(copy),
            ..copy.clone()
        })
        .collect();
    for part in named.chunks(AT_ONCE) {
        if library.lock().await.record(&mut current, part).await? == Outcome::Stale {
            return Ok(());
        }
    }
    if complete {
        library.lock().await.finish_scan(current).await?;
    }
    pictures.look(library, &root, found).await
}
