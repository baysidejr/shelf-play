//! Covers and wide pictures that are on this computer already: next to a film, or kept by a store's client.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use domain::{Found, Pictures, Provider};

use crate::{Contents, inside};

const PICTURES: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// Where the clients of the stores keep their pictures.
#[derive(Clone, Debug, Default)]
pub struct Clients {
    /// The folders that hold `appcache`.
    pub steam: Vec<PathBuf>,
    /// The `webcache` folder of GOG Galaxy.
    pub galaxy: Option<PathBuf>,
}

impl Clients {
    /// The usual places on this computer. A library folder can be the client's folder too.
    pub fn usual() -> Self {
        let below = |variable: &str, folder: &str| {
            let base = std::env::var_os(variable).filter(|base| !base.is_empty())?;
            Some(Path::new(&base).join(folder))
        };
        let steam = if cfg!(windows) {
            vec![below("ProgramFiles(x86)", "Steam")]
        } else if cfg!(target_os = "macos") {
            vec![below("HOME", "Library/Application Support/Steam")]
        } else {
            vec![below("HOME", ".local/share/Steam")]
        };
        Self {
            steam: steam.into_iter().flatten().collect(),
            galaxy: below("ProgramData", "GOG.com/Galaxy/webcache").filter(|_| cfg!(windows)),
        }
    }

    /// The pictures of a copy that `scan` found under `root`.
    pub fn pictures(&self, root: &Path, contents: &Contents, copy: &Found) -> Pictures {
        match contents {
            Contents::Movies => film_pictures(root, &copy.relative_path),
            _ if copy.provider == Provider::Steam => {
                let folders = self.steam.iter().map(PathBuf::as_path).chain([root]);
                folders
                    .map(|steam| steam_pictures(steam, &copy.external_id))
                    .find(|found| *found != Pictures::default())
                    .unwrap_or_default()
            }
            _ if copy.provider == Provider::Gog => self
                .galaxy
                .as_ref()
                .map(|galaxy| galaxy_pictures(galaxy, &copy.external_id))
                .unwrap_or_default(),
            _ => Pictures::default(),
        }
    }
}

/// Steam puts them in the folder of the game, or each in a folder below it.
fn steam_pictures(steam: &Path, id: &str) -> Pictures {
    let game = steam.join("appcache/librarycache").join(id);
    let below = entries(&game).into_iter().filter(|path| path.is_dir());
    let folders: Vec<PathBuf> = std::iter::once(game).chain(below).collect();
    let named = |name: &str| newest(folders.iter().map(|folder| folder.join(name)));
    Pictures {
        cover: named("library_600x900.jpg").or_else(|| named("library_capsule.jpg")),
        backdrop: named("library_hero.jpg"),
    }
}

/// Galaxy has a folder for each of its users. The other folders next to those hold web pages.
fn galaxy_pictures(galaxy: &Path, id: &str) -> Pictures {
    let files: Vec<PathBuf> = entries(galaxy)
        .into_iter()
        .flat_map(|user| entries(&user.join("gog").join(id)))
        .collect();
    let ending = |end: &str| {
        let files = files.iter().filter(|file| name(file).ends_with(end));
        newest(files.cloned())
    };
    Pictures {
        cover: ending("_glx_vertical_cover.webp"),
        backdrop: ending("_glx_bg_top_padding_7.webp"),
    }
}

/// The names that media servers use: `Film-poster.jpg`, and `poster.jpg` in a folder of its own.
fn film_pictures(root: &Path, film: &str) -> Pictures {
    let Some(path) = root
        .canonicalize()
        .ok()
        .and_then(|root| inside(&root, film))
    else {
        return Pictures::default();
    };
    let is_folder = path.is_dir();
    let folder = if is_folder {
        path.as_path()
    } else {
        path.parent().unwrap_or(root)
    };
    // Without links, because those could lead out of the folder.
    let files: Vec<PathBuf> = entries(folder)
        .into_iter()
        .filter(|file| file.symlink_metadata().is_ok_and(|data| data.is_file()))
        .collect();
    let stem = |file: &Path| {
        let stem = file.file_stem().unwrap_or_default();
        stem.to_string_lossy().to_lowercase()
    };
    let film = stem(&path);
    let videos = files
        .iter()
        .filter(|file| crate::movies::is_video(&name(file)));
    let own_folder = is_folder || (film_depth(root, &path) > 1 && videos.count() == 1);
    let find = |wanted: &[&str], bare: bool| {
        let mut names: Vec<String> = Vec::new();
        if !is_folder {
            names.extend(wanted.iter().map(|word| format!("{film}-{word}")));
            names.extend(bare.then(|| film.clone()));
        }
        if own_folder {
            names.extend(wanted.iter().map(|word| (*word).to_owned()));
        }
        names.iter().find_map(|wanted| {
            files
                .iter()
                .find(|file| is_picture(file) && stem(file) == *wanted)
                .cloned()
        })
    };
    Pictures {
        cover: find(&["poster", "cover", "folder", "movie"], true),
        backdrop: find(&["fanart", "backdrop", "background"], false),
    }
}

/// How many folders and files lead from the root to the film.
fn film_depth(root: &Path, film: &Path) -> usize {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    film.strip_prefix(root)
        .map_or(0, |path| path.components().count())
}

fn is_picture(file: &Path) -> bool {
    let extension = file.extension().unwrap_or_default().to_string_lossy();
    PICTURES.contains(&extension.to_lowercase().as_str())
}

fn name(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Sorted, so that the same files always give the same picture. A folder that is gone holds nothing.
fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .collect();
    paths.sort();
    paths
}

/// A client can keep the picture that an update replaced.
fn newest(files: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    files
        .filter_map(|file| {
            let data = fs::metadata(&file).ok().filter(fs::Metadata::is_file)?;
            Some((data.modified().unwrap_or(SystemTime::UNIX_EPOCH), file))
        })
        .max()
        .map(|(_, file)| file)
}
