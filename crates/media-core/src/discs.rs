//! Watches the disc drives. A disc gets a title in the library when somebody plays it, and that title stays
//! when the disc is taken out.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::{DiscDriveView, DiscFilm, DiscKind};
use desktop::DiscDrive;
use domain::{Found, Id, Provider, WorkKind};
use library::{Library, LibraryError};
use serde_json::json;
use tokio::sync::Mutex;

use crate::cartridges::{Drives, blocking};

const LOOK_AGAIN: Duration = Duration::from_secs(3);
/// Files on a disc that describe it. All of them are small.
const LARGEST: u64 = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum DiscError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("The disc was taken out, or another one took its place.")]
    Gone,
    #[error("The drive could not be used: {0}.")]
    Drive(std::io::Error),
    #[error("The film is still playing.")]
    InUse,
}

/// A film on a disc that is in a drive now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilmDisc {
    pub path: PathBuf,
    pub device: String,
    pub kind: DiscKind,
    pub title: String,
    /// The same for every copy of the same pressing, and another one for every other disc.
    pub identity: String,
}

#[derive(Clone)]
struct Slot {
    id: Id,
    drive: DiscDrive,
    film: Option<FilmDisc>,
}

#[derive(Default)]
struct Slots {
    insertions: u64,
    list: Vec<Slot>,
}

pub struct Discs {
    drives: Drives,
    slots: Mutex<Slots>,
}

impl Discs {
    pub fn new(drives: Drives) -> Self {
        Self {
            drives,
            slots: Mutex::default(),
        }
    }

    /// Follows discs as they come and go.
    pub async fn watch(&self, library: &Mutex<Library>) -> Result<(), LibraryError> {
        library.lock().await.no_discs().await?;
        loop {
            self.look(library, false).await?;
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// With `again` it also finds a disc drive that was just plugged in.
    pub async fn look(&self, library: &Mutex<Library>, again: bool) -> Result<(), LibraryError> {
        let mut slots = self.slots.lock().await;
        let drives = self.drives.clone();
        let found = blocking(move || drives.discs(again)).await?;
        let same = found.iter().eq(slots.list.iter().map(|slot| &slot.drive));
        if same && !again {
            return Ok(());
        }
        let mut list = Vec::new();
        for drive in found {
            let reading = drive.clone();
            let film = blocking(move || read(&reading)).await?;
            let before = slots
                .list
                .iter()
                .find(|slot| slot.drive == drive && slot.film == film);
            if let Some(before) = before {
                list.push(before.clone());
                continue;
            }
            slots.insertions += 1;
            let id = Id::try_from(format!("disc-{}", slots.insertions));
            let slot = Slot {
                id: id.map_err(std::io::Error::other)?,
                drive,
                film,
            };
            self.tell(library, &slot, false).await?;
            list.push(slot);
        }
        let device = |slot: &Slot| slot.drive.device.clone();
        for old in &slots.list {
            if !list.iter().any(|slot| device(slot) == device(old)) {
                let mut library = library.lock().await;
                library.root_gone(&root(&old.drive)).await?;
            }
        }
        let changed = !list
            .iter()
            .map(|slot| &slot.id)
            .eq(slots.list.iter().map(|slot| &slot.id));
        slots.list = list;
        if changed {
            library.lock().await.devices_changed().await?;
        }
        Ok(())
    }

    /// Records which film is in a drive. A disc that nobody played yet is only recorded with `add`.
    async fn tell(
        &self,
        library: &Mutex<Library>,
        slot: &Slot,
        add: bool,
    ) -> Result<(), LibraryError> {
        let mut library = library.lock().await;
        let root = root(&slot.drive);
        if let Some(film) = &slot.film {
            let known = library.copy_of(Provider::Disc, &film.identity).await?;
            if add || known.is_some() {
                let mut scan = library.begin_scan(&root).await?;
                let found = Found {
                    kind: WorkKind::Movie,
                    provider: Provider::Disc,
                    external_id: film.identity.clone(),
                    title: film.title.clone(),
                    relative_path: "disc".into(),
                };
                library.record(&mut scan, &[found]).await?;
                library.finish_scan(scan).await?;
                return Ok(());
            }
        }
        library.root_gone(&root).await
    }

    pub async fn view(&self, library: &Mutex<Library>) -> Result<Vec<DiscDriveView>, LibraryError> {
        let list = self.slots.lock().await.list.clone();
        let mut drives = Vec::new();
        for slot in list {
            drives.push(DiscDriveView {
                id: slot.id,
                name: slot.drive.device,
                has_disc: slot.drive.disc.is_some(),
                film: match slot.film {
                    Some(film) => Some(self.film(library, film).await?),
                    None => None,
                },
            });
        }
        Ok(drives)
    }

    async fn film(
        &self,
        library: &Mutex<Library>,
        film: FilmDisc,
    ) -> Result<DiscFilm, LibraryError> {
        let copy = library
            .lock()
            .await
            .copy_of(Provider::Disc, &film.identity)
            .await?;
        let (work_id, source_id) = copy.unzip();
        Ok(DiscFilm {
            title: film.title,
            kind: film.kind,
            work_id,
            source_id,
        })
    }

    /// Gives the disc a title in the library, so that it can start like everything else.
    pub async fn add(&self, library: &Mutex<Library>, disc: &Id) -> Result<DiscFilm, DiscError> {
        let slot = self.slot(disc).await?;
        let film = slot.film.clone().ok_or(DiscError::Gone)?;
        self.tell(library, &slot, true).await?;
        Ok(self.film(library, film).await?)
    }

    /// The film in a drive, read from the disc again.
    pub async fn check(&self, disc: &Id) -> Result<FilmDisc, DiscError> {
        let slot = self.slot(disc).await?;
        let film = slot.film.ok_or(DiscError::Gone)?;
        let now = blocking(move || read(&slot.drive)).await?;
        now.filter(|now| *now == film).ok_or(DiscError::Gone)
    }

    pub async fn eject(&self, library: &Mutex<Library>, disc: &Id) -> Result<(), DiscError> {
        let slot = self.slot(disc).await?;
        if let Some(film) = &slot.film {
            let mut library = library.lock().await;
            if let Some((_, source)) = library.copy_of(Provider::Disc, &film.identity).await?
                && library.is_in_use(&source).await?
            {
                return Err(DiscError::InUse);
            }
        }
        let result = blocking(move || desktop::eject(slot.drive.path())).await?;
        result.map_err(DiscError::Drive)?;
        Ok(self.look(library, true).await?)
    }

    async fn slot(&self, disc: &Id) -> Result<Slot, DiscError> {
        let slots = self.slots.lock().await;
        let slot = slots.list.iter().find(|slot| slot.id == *disc);
        slot.cloned().ok_or(DiscError::Gone)
    }
}

/// The library's name for what is in a drive.
fn root(drive: &DiscDrive) -> String {
    format!("disc:{}", drive.device)
}

/// Finds the disc of a title in any of the drives.
pub fn find(drives: &Drives, identity: &str) -> Option<FilmDisc> {
    let list = drives.discs(false);
    let mut films = list.iter().filter_map(read);
    films.find(|film| film.identity == identity)
}

/// `None` for an empty drive, and for a disc without a film.
fn read(drive: &DiscDrive) -> Option<FilmDisc> {
    let disc = drive.disc.as_ref()?;
    let (kind, files, list) = if disc.path.join("BDMV/index.bdmv").is_file() {
        let files = ["BDMV/index.bdmv", "BDMV/MovieObject.bdmv"];
        (DiscKind::Bluray, files, "BDMV/PLAYLIST")
    } else if disc.path.join("VIDEO_TS/VIDEO_TS.IFO").is_file() {
        let files = ["VIDEO_TS/VIDEO_TS.IFO", "VIDEO_TS/VTS_01_0.IFO"];
        (DiscKind::Dvd, files, "VIDEO_TS")
    } else {
        return None;
    };
    let digests = files.map(|file| {
        let file = fs::File::open(disc.path.join(file)).ok()?;
        packaging::digest(std::io::Read::take(file, LARGEST)).ok()
    });
    let mut listing: Vec<(String, u64)> = fs::read_dir(disc.path.join(list))
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().to_uppercase();
            Some((name, entry.metadata().ok()?.len()))
        })
        .collect();
    listing.sort();
    let all = json!([digests, listing]).to_string();
    Some(FilmDisc {
        title: disc_title(&disc.path, &disc.label),
        path: disc.path.clone(),
        device: drive.device.clone(),
        kind,
        identity: packaging::digest(all.as_bytes()).ok()?,
    })
}

/// Blu-rays can say what they are called. Otherwise there is only the name of the volume.
fn disc_title(path: &Path, label: &str) -> String {
    let named = fs::read_to_string(path.join("BDMV/META/DL/bdmt_eng.xml"));
    if let Ok(text) = named
        && let Some((_, rest)) = text.split_once("<di:name>")
        && let Some((name, _)) = rest.split_once("</di:name>")
        && !name.trim().is_empty()
        && !name.contains(['<', '&'])
        && name.len() <= 200
    {
        return name.trim().to_owned();
    }
    let words = label.replace(['_', '.'], " ");
    let words: Vec<String> = words
        .split_whitespace()
        .map(|word| match word.chars().next() {
            // Nobody wants to be shouted at.
            Some(first) if !word.chars().any(char::is_lowercase) => {
                first.to_string() + &word[first.len_utf8()..].to_lowercase()
            }
            _ => word.to_owned(),
        })
        .collect();
    if words.is_empty() {
        return "Untitled disc".into();
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as Shared};

    use desktop::Disc;
    use library::Filter;

    use super::*;

    fn press(folder: &Path, files: &[(&str, &str)]) {
        for (file, text) in files {
            let file = folder.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
    }

    #[tokio::test]
    async fn a_disc_joins_the_library_when_it_is_played() {
        let folder = std::env::temp_dir().join(format!("shelf-play-discs-{}", std::process::id()));
        press(
            &folder,
            &[
                ("harbor/VIDEO_TS/VIDEO_TS.IFO", "one"),
                ("harbor/VIDEO_TS/VTS_01_1.VOB", "film"),
            ],
        );
        press(
            &folder,
            &[
                ("pier/BDMV/index.bdmv", "two"),
                ("pier/BDMV/PLAYLIST/00001.mpls", ""),
                (
                    "pier/BDMV/META/DL/bdmt_eng.xml",
                    "<a><di:name>The Long Pier</di:name></a>",
                ),
            ],
        );
        press(&folder, &[("music/readme.txt", "no film")]);
        let library = Mutex::new(Library::open(&folder.join("data")).await.unwrap());
        let inside = Arc::new(Shared::new(None::<Disc>));
        let discs = Discs::new(Drives::new(Vec::new).with_discs({
            let inside = inside.clone();
            move |_| {
                vec![DiscDrive {
                    device: "E:".into(),
                    disc: inside.lock().unwrap().clone(),
                }]
            }
        }));
        let insert = async |name: &str, label: &str| {
            *inside.lock().unwrap() = Some(Disc {
                path: folder.join(name),
                label: label.into(),
            });
            discs.look(&library, false).await.unwrap();
            discs.view(&library).await.unwrap().remove(0)
        };
        let shelf = async || {
            let page = library
                .lock()
                .await
                .browse(&Filter::default(), None, 10)
                .await;
            let cards = page.unwrap().cards.into_iter();
            cards
                .map(|card| (card.title, card.available))
                .collect::<Vec<_>>()
        };

        discs.look(&library, false).await.unwrap();
        assert!(!discs.view(&library).await.unwrap()[0].has_disc);
        let harbor = insert("harbor", "HARBOR_LIGHTS").await;
        let film = harbor.film.unwrap();
        assert_eq!(
            (film.title.as_str(), film.kind),
            ("Harbor Lights", DiscKind::Dvd)
        );
        assert_eq!(film.work_id, None);
        assert_eq!(shelf().await, []);
        let added = discs.add(&library, &harbor.id).await.unwrap();
        assert!(added.source_id.is_some());
        assert_eq!(shelf().await, [("Harbor Lights".to_owned(), true)]);

        // An action never reaches a disc that took the place of another one.
        let pier = insert("pier", "PIER").await;
        assert_eq!(pier.film.unwrap().title, "The Long Pier");
        assert_eq!(shelf().await, [("Harbor Lights".to_owned(), false)]);
        for result in [
            discs.add(&library, &harbor.id).await.err(),
            discs.eject(&library, &harbor.id).await.err(),
        ] {
            assert!(matches!(result, Some(DiscError::Gone)));
        }
        let music = insert("music", "").await;
        assert!(music.has_disc && music.film.is_none());

        // The same disc is the same title, whatever the drive calls it.
        let again = insert("harbor", "HARBOR LIGHTS").await;
        assert_eq!(again.film.unwrap().work_id, added.work_id);
        assert_eq!(shelf().await, [("Harbor Lights".to_owned(), true)]);
        // Windows may still have the closed library open.
        drop(library);
        let _ = fs::remove_dir_all(&folder);
    }
}
