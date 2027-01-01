//! The folders that the owner approved, in `roots.json`. Only this file holds their paths. Settings shows and
//! changes them, and the owner can also edit the file.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use contracts::{AddFolder, FolderContents, FolderView, FoldersView};
use domain::{Found, Provider};
use library::{Library, LibraryError, Outcome};
use local_games::{Clients, Contents, Seen, scan, steam_libraries};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::pictures::PictureFinder;

/// Small enough that a button press never waits long for a scan.
const AT_ONCE: usize = 10;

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

#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("That folder is not there.")]
    Gone,
    #[error("That folder is in the list already.")]
    Listed,
    #[error("There are no games or films in that folder.")]
    Nothing,
    /// The owner's other folders are in it, so nothing may write over it.
    #[error("roots.json can't be read. Look for a missing comma or quote.")]
    Damaged,
    #[error(transparent)]
    Io(#[from] Error),
}

pub fn folders(data: &Path) -> Result<FoldersView, FolderError> {
    let roots = readable(data)?;
    let view = |root: &Root| FolderView {
        name: root.name.clone(),
        path: root.path.to_string_lossy().into_owned(),
        contents: match root.contents {
            Contents::Steam => FolderContents::Steam,
            Contents::Gog => FolderContents::Gog,
            Contents::Movies => FolderContents::Movies,
            Contents::Manual(_) => FolderContents::Manual,
        },
        is_there: root.path.is_dir(),
    };
    let suggested = usual_folders().into_iter();
    let suggested = suggested.filter(|(path, _)| path.is_dir() && !is_listed(&roots, path));
    let suggested = suggested.map(|(path, contents)| {
        view(&Root {
            name: String::new(),
            path,
            contents,
        })
    });
    Ok(FoldersView {
        suggested: suggested.collect(),
        folders: roots.iter().map(view).collect(),
    })
}

/// Where Steam and GOG put games unless somebody tells them otherwise.
fn usual_folders() -> Vec<(PathBuf, Contents)> {
    let mut folders: Vec<(PathBuf, Contents)> = Vec::new();
    for steam in Clients::usual().steam {
        let libraries = steam_libraries(&steam).unwrap_or_default();
        for library in [steam].into_iter().chain(libraries) {
            if !folders.iter().any(|(known, _)| is_same(known, &library)) {
                folders.push((library, Contents::Steam));
            }
        }
    }
    if cfg!(windows) {
        for gog in ["C:/GOG Games", "C:/Program Files (x86)/GOG Galaxy/Games"] {
            folders.push((gog.into(), Contents::Gog));
        }
    }
    folders
}

/// Lists the folder of Steam once it is there, and says whether that is done. Only for a system that is all
/// ours, where nobody else would. Who takes it off the list again is not asked twice.
pub fn add_steam(data: &Path) -> Result<bool, FolderError> {
    let done = data.join("steam-added");
    if done.exists() {
        return Ok(true);
    }
    let mut usual = usual_folders().into_iter();
    let is_steam = |(path, contents): &(PathBuf, Contents)| {
        *contents == Contents::Steam && path.join("steamapps").is_dir()
    };
    let Some((path, _)) = usual.find(is_steam) else {
        return Ok(false);
    };
    let wanted = AddFolder {
        path: path.to_string_lossy().into_owned(),
        contents: Some(FolderContents::Steam),
    };
    match add_folder(data, &wanted) {
        Ok(_) | Err(FolderError::Listed) => std::fs::write(done, "")?,
        Err(error) => return Err(error),
    }
    Ok(true)
}

fn is_same(one: &Path, other: &Path) -> bool {
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        _ => one == other,
    }
}

fn is_listed(roots: &[Root], path: &Path) -> bool {
    roots.iter().any(|root| is_same(&root.path, path))
}

pub fn add_folder(data: &Path, wanted: &AddFolder) -> Result<FolderView, FolderError> {
    let mut path = PathBuf::from(&wanted.path);
    if !path.is_absolute() || !path.is_dir() {
        return Err(FolderError::Gone);
    }
    // A Steam library is the folder around this one.
    if path.file_name().is_some_and(|name| name == "steamapps") {
        path.pop();
    }
    let mut roots = readable(data)?;
    if is_listed(&roots, &path) {
        return Err(FolderError::Listed);
    }
    let contents = match wanted.contents {
        Some(FolderContents::Steam) => Contents::Steam,
        Some(FolderContents::Gog) => Contents::Gog,
        Some(FolderContents::Movies) => Contents::Movies,
        Some(FolderContents::Manual) => return Err(FolderError::Nothing),
        None => look_into(&path).ok_or(FolderError::Nothing)?,
    };
    roots.push(Root {
        name: free_name(&roots, &path),
        path,
        contents,
    });
    write_roots(data, &roots)?;
    let mut now = folders(data)?.folders;
    now.pop().ok_or(FolderError::Gone)
}

/// Returns false when there is no such folder.
pub fn remove_folder(data: &Path, name: &str) -> Result<bool, FolderError> {
    let mut roots = readable(data)?;
    let before = roots.len();
    roots.retain(|root| root.name != name);
    if roots.len() < before {
        write_roots(data, &roots)?;
    }
    Ok(roots.len() < before)
}

fn look_into(path: &Path) -> Option<Contents> {
    if path.join("steamapps").is_dir() {
        return Some(Contents::Steam);
    }
    let holds = |contents: &Contents| match scan(path, contents) {
        Seen::Games { found, .. } => !found.is_empty(),
        Seen::Gone => false,
    };
    [Contents::Gog, Contents::Movies].into_iter().find(holds)
}

/// The library knows the films in a folder by this name, so the same folder gets the same one again.
fn free_name(roots: &[Root], path: &Path) -> String {
    let name = match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        // A whole drive, such as `E:/`.
        None => path.to_string_lossy().replace(['/', '\\', ':'], ""),
    };
    let name = if name.is_empty() { "all".into() } else { name };
    let is_free = |name: &str| roots.iter().all(|root| root.name != name);
    if is_free(&name) {
        return name;
    }
    let numbered = (2..).map(|number| format!("{name} {number}"));
    numbered
        .into_iter()
        .find(|name| is_free(name))
        .unwrap_or(name)
}

fn readable(data: &Path) -> Result<Vec<Root>, FolderError> {
    read_roots(data).map_err(|error| match error.kind() {
        ErrorKind::InvalidData | ErrorKind::UnexpectedEof => FolderError::Damaged,
        _ => FolderError::Io(error),
    })
}

fn write_roots(data: &Path, roots: &[Root]) -> std::io::Result<()> {
    let draft = data.join("roots.tmp");
    std::fs::write(&draft, serde_json::to_vec_pretty(roots)?)?;
    std::fs::rename(draft, data.join("roots.json"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_adds_and_removes_folders() {
        let data = std::env::temp_dir().join(format!("shelf-play-roots-{}", std::process::id()));
        let make = |folder: &str| std::fs::create_dir_all(data.join(folder)).unwrap();
        for folder in [
            "Steam/steamapps",
            "one/Films/Heat (1995)",
            "two/Films",
            "GOG/Tide",
        ] {
            make(folder);
        }
        std::fs::write(data.join("one/Films/Heat (1995)/heat.mkv"), "a film").unwrap();
        let info = r#"{"gameId": "23", "rootGameId": "23", "name": "Tide"}"#;
        std::fs::write(data.join("GOG/Tide/goggame-23.info"), info).unwrap();
        let add = |folder: &str, contents| {
            let path = data.join(folder).to_string_lossy().into_owned();
            add_folder(&data, &AddFolder { path, contents })
        };
        let added = add("Steam/steamapps", None).unwrap();
        assert_eq!(
            (added.name.as_str(), added.contents),
            ("Steam", FolderContents::Steam)
        );
        assert!(matches!(add("Steam", None), Err(FolderError::Listed)));
        assert_eq!(add("GOG", None).unwrap().contents, FolderContents::Gog);
        assert_eq!(
            add("one/Films", None).unwrap().contents,
            FolderContents::Movies
        );
        assert!(matches!(add("two/Films", None), Err(FolderError::Nothing)));
        // Saved discs can go into an empty one.
        let second = add("two/Films", Some(FolderContents::Movies)).unwrap();
        assert_eq!(second.name, "Films 2");
        assert!(matches!(add("nowhere", None), Err(FolderError::Gone)));

        assert!(remove_folder(&data, "Films").unwrap());
        assert!(!remove_folder(&data, "Films").unwrap());
        assert_eq!(
            add("one/Films", None).unwrap().name,
            "Films",
            "its films keep their names"
        );

        std::fs::write(data.join("roots.json"), "[{").unwrap();
        assert!(matches!(add("GOG", None), Err(FolderError::Damaged)));
        assert_eq!(std::fs::read(data.join("roots.json")).unwrap(), b"[{");
        std::fs::remove_dir_all(data).unwrap();
    }
}
