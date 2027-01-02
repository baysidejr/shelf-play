//! The folders that the owner approved, in `roots.json`. Only this file holds their paths. Settings shows and
//! changes them, and the owner can also edit the file.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use contracts::{AddFolder, FolderContents, FolderView, FoldersView};
use desktop::Volume;
use domain::{Found, Provider};
use library::{Library, LibraryError, Outcome};
use local_games::{Contents, Seen, scan};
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
    Ok(FoldersView {
        folders: roots.iter().map(view).collect(),
        left_out: left_out(data).iter().map(view).collect(),
    })
}

/// What people call the folder with their films on a drive.
const FILMS: [&str; 5] = ["films", "movies", "videos", "peliculas", "películas"];
/// Folders that the owner took off the list, so that nothing adds them again.
const LEFT_OUT: &str = "left-out.json";

/// What the system looks after by itself, so that nobody has to go through folders with a controller.
#[derive(Clone, Debug, Default)]
pub struct Usual {
    /// The libraries of Steam that are connected.
    pub steam: Vec<PathBuf>,
    /// The drives that are connected.
    pub drives: Vec<Volume>,
    /// For films on this computer, such as saved discs.
    pub films: Option<PathBuf>,
}

/// Lists the folders of Steam, the films on this computer and the films on drives. Says whether any was new.
/// Games on a drive are for its owner to approve, as a cartridge.
pub fn add_usual(data: &Path, usual: &Usual) -> Result<bool, FolderError> {
    let mut roots = readable(data)?;
    let left_out = left_out(data);
    let before = roots.len();
    let mut add = |path: PathBuf, name: Option<&str>, contents: Contents| {
        if !is_listed(&roots, &path) && !is_listed(&left_out, &path) {
            let name = name.map_or_else(|| name_of(&path), str::to_owned);
            roots.push(Root {
                name: free_name(&roots, name),
                path,
                contents,
            });
        }
    };
    for library in &usual.steam {
        add(library.clone(), None, Contents::Steam);
    }
    if let Some(films) = &usual.films {
        std::fs::create_dir_all(films)?;
        add(films.clone(), None, Contents::Movies);
    }
    for drive in &usual.drives {
        let Ok(entries) = drive.path.read_dir() else {
            continue;
        };
        let mut folders: Vec<PathBuf> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                FILMS.contains(&name.as_str())
            })
            .map(|entry| entry.path())
            .collect();
        folders.sort();
        for folder in folders {
            add(folder, Some(&drive.name), Contents::Movies);
        }
    }
    let is_new = roots.len() > before;
    if is_new {
        write_roots(data, &roots)?;
    }
    Ok(is_new)
}

/// The folders with films, and when something was last put into each or taken out.
pub fn film_folders(data: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let roots = read_roots(data).unwrap_or_default().into_iter();
    roots
        .filter(|root| root.contents == Contents::Movies)
        .map(|root| {
            let changed = root.path.metadata().and_then(|folder| folder.modified());
            (root.path, changed.ok())
        })
        .collect()
}

/// Nothing is lost when this file is damaged, except that a folder can come back.
fn left_out(data: &Path) -> Vec<Root> {
    let text = std::fs::read(data.join(LEFT_OUT)).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

fn leave_out(data: &Path, roots: &[Root]) -> std::io::Result<()> {
    std::fs::write(data.join(LEFT_OUT), serde_json::to_vec_pretty(roots)?)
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
    let mut left_out = left_out(data);
    let root = match left_out.iter().position(|root| is_same(&root.path, &path)) {
        // The library still knows its films by the old name.
        Some(before) => left_out.remove(before),
        None => Root {
            name: name_of(&path),
            contents: match wanted.contents {
                Some(FolderContents::Steam) => Contents::Steam,
                Some(FolderContents::Gog) => Contents::Gog,
                Some(FolderContents::Movies) => Contents::Movies,
                Some(FolderContents::Manual) => return Err(FolderError::Nothing),
                None => look_into(&path).ok_or(FolderError::Nothing)?,
            },
            path,
        },
    };
    let name = free_name(&roots, root.name.clone());
    roots.push(Root { name, ..root });
    leave_out(data, &left_out)?;
    write_roots(data, &roots)?;
    let mut now = folders(data)?.folders;
    now.pop().ok_or(FolderError::Gone)
}

/// Returns false when there is no such folder.
pub fn remove_folder(data: &Path, name: &str) -> Result<bool, FolderError> {
    let mut roots = readable(data)?;
    let Some(place) = roots.iter().position(|root| root.name == name) else {
        return Ok(false);
    };
    let gone = roots.remove(place);
    let mut left_out = left_out(data);
    left_out.push(gone);
    leave_out(data, &left_out)?;
    write_roots(data, &roots)?;
    Ok(true)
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

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.is_empty() {
        "all".into()
    } else {
        name.into_owned()
    }
}

/// The library knows the films in a folder by this name, so the same folder gets the same one again.
fn free_name(roots: &[Root], name: String) -> String {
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
    fn the_system_finds_the_folders_by_itself() {
        let data = std::env::temp_dir().join(format!("shelf-play-usual-{}", std::process::id()));
        for folder in ["Steam/steamapps", "Red/MOVIES", "Red/Games", "Blue/Papers"] {
            std::fs::create_dir_all(data.join(folder)).unwrap();
        }
        let drive = |name: &str| Volume {
            id: name.into(),
            path: data.join(name),
            name: name.into(),
        };
        let usual = Usual {
            steam: vec![data.join("Steam")],
            drives: vec![drive("Red"), drive("Blue")],
            films: Some(data.join("Films")),
        };
        assert!(add_usual(&data, &usual).unwrap());
        assert!(!add_usual(&data, &usual).unwrap(), "they are there already");
        let names = || {
            let roots = read_roots(&data).unwrap().into_iter();
            roots.map(|root| root.name).collect::<Vec<_>>()
        };
        assert_eq!(names(), ["Steam", "Films", "Red"]);
        assert!(data.join("Films").is_dir());
        // What the owner takes off the list stays off.
        assert!(remove_folder(&data, "Red").unwrap());
        assert!(!add_usual(&data, &usual).unwrap());
        assert_eq!(names(), ["Steam", "Films"]);
        let again = AddFolder {
            path: folders(&data).unwrap().left_out[0].path.clone(),
            contents: None,
        };
        assert_eq!(add_folder(&data, &again).unwrap().name, "Red");
        assert!(folders(&data).unwrap().left_out.is_empty());
        std::fs::remove_dir_all(data).unwrap();
    }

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
