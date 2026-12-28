//! Films in a folder: video files, and copies of whole discs.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use domain::{Found, Provider, WorkKind};

use crate::{Games, inside, sorted};

const VIDEOS: [&str; 11] = [
    "avi", "iso", "m2ts", "m4v", "mkv", "mov", "mp4", "mpg", "ts", "webm", "wmv",
];
/// Folders that media servers and people use for everything that is not the film itself.
const EXTRAS: [&str; 9] = [
    "behind the scenes",
    "deleted scenes",
    "extras",
    "featurettes",
    "interviews",
    "sample",
    "samples",
    "subs",
    "trailers",
];
/// Deep enough for a collection in a genre folder, and never endless.
const DEEPEST: usize = 4;

/// What a player has to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Film {
    File,
    /// The copy of a DVD or Blu-ray, with its menus.
    DiscFolder,
}

/// The real path of a film below the approved folder, unless it is gone.
pub fn film(root: &Path, relative: &str) -> Option<(PathBuf, Film)> {
    let found = inside(&root.canonicalize().ok()?, relative)?;
    let kind = if is_disc(&found) {
        Film::DiscFolder
    } else if found.is_file() {
        Film::File
    } else {
        return None;
    };
    // Players on Windows cannot all read the form that `canonicalize` gives.
    Some((root.join(relative), kind))
}

/// The film in one folder at the top of `root`, the way that a scan finds it.
pub fn film_in(root: &Path, folder: &str) -> Option<Found> {
    let root = root.canonicalize().ok()?;
    let path = inside(&root, folder)?;
    if is_disc(&path) {
        return Some(movie(title(folder), folder.to_owned()));
    }
    let mut found = Vec::new();
    look(&root, folder, 1, &mut found, &mut true).ok()?;
    found.into_iter().next()
}

/// Whether a folder holds the files of a DVD or Blu-ray.
pub fn is_disc(folder: &Path) -> bool {
    folder.join("VIDEO_TS/VIDEO_TS.IFO").is_file() || folder.join("BDMV/index.bdmv").is_file()
}

pub fn movies(root: &Path) -> Games {
    let mut found = Vec::new();
    let mut complete = true;
    look(root, "", 0, &mut found, &mut complete)?;
    Ok((sorted(found), complete))
}

fn look(
    root: &Path,
    folder: &str,
    depth: usize,
    found: &mut Vec<Found>,
    complete: &mut bool,
) -> std::io::Result<()> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join(folder))? {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else {
            *complete = false;
            continue;
        };
        // Backups are written to a hidden folder until they are complete.
        if name.starts_with(['.', '$', '@']) || name == "System Volume Information" {
            continue;
        }
        let relative = match folder {
            "" => name.to_owned(),
            _ => format!("{folder}/{name}"),
        };
        let Some(path) = inside(root, &relative) else {
            continue;
        };
        if path.is_file() {
            if is_video(name) {
                files.push(relative);
            }
        } else if is_disc(&path) {
            found.push(movie(title(name), relative));
        } else if depth < DEEPEST && !EXTRAS.contains(&name.to_lowercase().as_str()) {
            match look(root, &relative, depth + 1, found, complete) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(_) => *complete = false,
            }
        }
    }
    // A film in a folder of its own is called what the folder is called. Files have odder names.
    let own_folder = folder.rsplit('/').next().filter(|name| !name.is_empty());
    if let ([file], Some(name)) = (files.as_slice(), own_folder) {
        found.push(movie(title(name), file.clone()));
    } else {
        for file in files {
            let name = file.rsplit('/').next().unwrap_or(&file);
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
            found.push(movie(title(stem), file.clone()));
        }
    }
    Ok(())
}

pub fn is_video(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let stem = stem.to_lowercase();
    VIDEOS.contains(&extension.to_lowercase().as_str())
        && !stem.ends_with("-trailer")
        && !stem.ends_with("-sample")
}

/// Names without spaces use dots or underscores for them.
fn title(name: &str) -> String {
    if name.contains(' ') {
        return name.trim().to_owned();
    }
    name.replace(['.', '_'], " ").trim().to_owned()
}

fn movie(title: String, relative_path: String) -> Found {
    Found {
        kind: WorkKind::Movie,
        provider: Provider::File,
        // The caller puts the name of the folder in front, as two folders can hold the same path.
        external_id: relative_path.clone(),
        title,
        relative_path,
    }
}
