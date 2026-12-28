//! Gives titles the pictures that are on this computer already.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use domain::{Found, Pictures};
use library::{Library, LibraryError, Shown};
use local_games::Clients;
use tokio::sync::Mutex;

use crate::roots::Root;

/// Small enough that a button press never waits long, and large enough that the shelves are not read again
/// for every single picture.
const AT_ONCE: usize = 20;

/// Remembers which files were copied, so that each is read only once.
#[derive(Default)]
pub struct PictureFinder {
    clients: Clients,
    seen: HashMap<PathBuf, (SystemTime, u64)>,
}

impl PictureFinder {
    pub fn new(clients: Clients) -> Self {
        Self {
            clients,
            seen: HashMap::new(),
        }
    }

    pub async fn look(
        &mut self,
        library: &Mutex<Library>,
        root: &Root,
        found: Vec<Found>,
    ) -> Result<(), LibraryError> {
        let (clients, root) = (self.clients.clone(), root.clone());
        let pictures = tokio::task::spawn_blocking(move || {
            let pictures = clients.pictures(&root.path, &root.contents, &found);
            let shown = found
                .into_iter()
                .zip(pictures)
                .map(|(copy, pictures)| Shown {
                    pictures,
                    provider: copy.provider,
                    external_id: root.external_id(&copy),
                });
            shown.collect::<Vec<_>>()
        })
        .await
        .map_err(std::io::Error::other)?;
        let new: Vec<Shown> = pictures
            .into_iter()
            .map(|mut shown| {
                shown.pictures = Pictures {
                    cover: self.unseen(shown.pictures.cover),
                    backdrop: self.unseen(shown.pictures.backdrop),
                };
                shown
            })
            .filter(|shown| shown.pictures != Pictures::default())
            .collect();
        for part in new.chunks(AT_ONCE) {
            library.lock().await.show_pictures(part).await?;
        }
        Ok(())
    }

    fn unseen(&mut self, file: Option<PathBuf>) -> Option<PathBuf> {
        let file = file?;
        let data = file.metadata().ok()?;
        let now = (data.modified().ok()?, data.len());
        (self.seen.insert(file.clone(), now) != Some(now)).then_some(file)
    }
}
