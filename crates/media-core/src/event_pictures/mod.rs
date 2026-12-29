//! A picture for every event of a history. Histories that people share can't hold other people's pictures, so
//! each computer finds them for itself and keeps its own copy, with a word on whose picture it is. It looks at
//! what a store sold on the day of the event, then at the pages that the event names as its sources, and at last
//! takes a screenshot of the game from its store.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use domain::{ArtifactKind, Category, Event, Evidence, Precision, Provider};
use library::{Illustrated, Illustration, Library};
use reqwest::{Client, Url, redirect::Policy};
use tokio::sync::{Mutex, Notify};
use tokio::time::{sleep, timeout};

use crate::Failure;
use crate::choices;
use crate::log::Log;
use crate::stores::{Unread, read};
use pages::Pages;
use shops::Shelf;

mod pages;
mod shops;

const ANSWER: Duration = Duration::from_secs(20);
/// Nobody is asked more often than this.
const PAUSE: Duration = Duration::from_millis(300);
/// The next look after one that failed, and after one that found all there is.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);
/// Several changes of the library often come together.
const SETTLE: Duration = Duration::from_secs(3);
/// Pages get their pictures later sometimes.
const FRESH: i64 = 30 * 24 * 60 * 60 * 1_000;
const LARGEST: usize = 16 * 1024 * 1024;
/// The short and the long side. Smaller ones look bad on a TV, and are signs and buttons most of the time.
/// The covers of old games are often only this large.
const SMALLEST: (usize, usize) = (200, 380);

/// Which pages can be read for their pictures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Those that everybody can read. Anyone can write a history, so an address in it could name something in
    /// the owner's own network.
    Public,
    /// One address that stands in for all others, for tests.
    StandIn(String),
    Nowhere,
}

/// Where pictures of events come from. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct PictureSites {
    pub gog_games: String,
    pub steam_apps: String,
    pub steam_details: String,
    pub steam_pictures: String,
    pub pages: Reach,
}

impl Default for PictureSites {
    fn default() -> Self {
        Self {
            gog_games: "https://api.gog.com/v2/games".into(),
            steam_apps: "https://store.steampowered.com/api/appdetails".into(),
            steam_details: "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/".into(),
            steam_pictures: "https://shared.fastly.steamstatic.com/store_item_assets/".into(),
            pages: Reach::Public,
        }
    }
}

impl PictureSites {
    /// For tests, which ask nobody on the internet.
    pub fn nobody() -> Self {
        let nobody = "http://127.0.0.1:9".to_owned();
        Self {
            gog_games: nobody.clone(),
            steam_apps: nobody.clone(),
            steam_details: nobody.clone(),
            steam_pictures: nobody,
            pages: Reach::Nowhere,
        }
    }
}

/// A picture that somebody has on the internet.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Offer {
    address: String,
    credit: String,
    is_from_store: bool,
}

pub struct EventPictures {
    data: PathBuf,
    client: Client,
    pages: Pages,
    sites: PictureSites,
    /// Somebody wants pictures right now.
    look_now: Notify,
}

impl EventPictures {
    pub fn new(data: &Path, sites: PictureSites) -> reqwest::Result<Self> {
        let client = Client::builder().timeout(ANSWER).redirect(Policy::none());
        Ok(Self {
            data: data.into(),
            client: client.user_agent("media-center").build()?,
            pages: Pages::new(sites.pages.clone())?,
            sites,
            look_now: Notify::new(),
        })
    }

    pub fn look_soon(&self) {
        self.look_now.notify_one();
    }

    /// Looks whenever the library changes, and now and then.
    pub async fn work(&self, library: &Mutex<Library>, log: &Log) {
        loop {
            // Before the look, so that no change gets lost. A restored library has a new one.
            let mut changes = library.lock().await.watch();
            match self.look(library).await {
                Ok(0) => {}
                Ok(_) => log.note("found pictures for timelines"),
                Err(error) => {
                    log.problem("pictures for timelines", error.as_ref());
                    let _ = timeout(LOOK_AGAIN, self.look_now.notified()).await;
                    continue;
                }
            }
            tokio::select! {
                () = self.look_now.notified() => {}
                _ = timeout(LOOK_AGAIN, changes.changed()) => sleep(SETTLE).await,
            }
        }
    }

    /// Says how many pictures it found.
    async fn look(&self, library: &Mutex<Library>) -> Result<usize, Failure> {
        if !choices::timeline_pictures(&self.data)? {
            return Ok(0);
        }
        let mut found = 0;
        let histories = library.lock().await.illustrated(FRESH).await?;
        let mut problem = None;
        for history in histories {
            // A store that has trouble with one game never holds up the others.
            match self.illustrate(library, &history).await {
                Ok(more) => found += more,
                Err(error) => problem = Some(error),
            }
        }
        problem.map_or(Ok(found), Err)
    }

    async fn illustrate(
        &self,
        library: &Mutex<Library>,
        history: &Illustrated,
    ) -> Result<usize, Failure> {
        let events = history.story.events();
        let wanting: Vec<&Event> = events
            .filter(|event| wants_one(event) && !history.done.contains_key(&event.id))
            .collect();
        if wanting.is_empty() {
            return Ok(0);
        }
        let shelf = self.shelf(&history.numbers).await?;
        let mut turn = Turn {
            used: history.done.values().flatten().cloned().collect(),
            seen: HashMap::new(),
        };
        let mut found = 0;
        for event in wanting {
            // Somebody can turn it off while it is at work.
            if !choices::timeline_pictures(&self.data)? {
                break;
            }
            let find = self.find(library, history, event, &shelf, &mut turn);
            if find.await? {
                found += 1;
            } else if shelf.is_empty() && !self.pages.has_heard() {
                // This computer is offline, so the next look has to try again.
                break;
            } else {
                let id = &history.story.id;
                library.lock().await.without_picture(id, &event.id).await?;
            }
        }
        Ok(found)
    }

    async fn shelf(&self, numbers: &[(Provider, String)]) -> Result<Shelf, Unread> {
        let mut shelf = Shelf::default();
        for (provider, number) in numbers {
            // Tests and older versions have numbers that are none.
            if number.parse::<u32>().is_err() {
                continue;
            }
            match provider {
                Provider::Gog => self.gog(number, &mut shelf).await?,
                _ => self.steam(number, &mut shelf).await?,
            }
        }
        Ok(shelf)
    }

    /// Takes the first picture that is good and that no other event has.
    async fn find(
        &self,
        library: &Mutex<Library>,
        history: &Illustrated,
        event: &Event,
        shelf: &Shelf,
        turn: &mut Turn,
    ) -> Result<bool, Failure> {
        for offer in shelf.sold_for(event) {
            if self.take(library, history, event, offer, turn).await? {
                return Ok(true);
            }
        }
        for source in &event.sources {
            let Evidence::Link { url, .. } = source else {
                continue;
            };
            let Some(page) = self.pages.address(url) else {
                continue;
            };
            if !turn.seen.contains_key(page.as_str()) {
                sleep(PAUSE).await;
                let offer = self.pages.picture_of(&page).await;
                turn.seen.insert(page.to_string(), offer);
            }
            let offer = turn.seen[page.as_str()].clone();
            if let Some(offer) = offer
                && self.take(library, history, event, &offer, turn).await?
            {
                return Ok(true);
            }
        }
        for offer in shelf.screenshots_for(event) {
            if self.take(library, history, event, offer, turn).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Copies it into the library. `false` when it can't be used for this event.
    async fn take(
        &self,
        library: &Mutex<Library>,
        history: &Illustrated,
        event: &Event,
        offer: &Offer,
        turn: &mut Turn,
    ) -> Result<bool, Failure> {
        if !turn.used.insert(offer.address.clone()) {
            return Ok(false);
        }
        sleep(PAUSE).await;
        let picture = if offer.is_from_store {
            let request = self.client.get(&offer.address);
            read(request, LARGEST).await.ok().map(|(_, bytes)| bytes)
        } else {
            match Url::parse(&offer.address) {
                Ok(address) => self.pages.picture(address).await,
                Err(_) => None,
            }
        };
        let Some(picture) = picture else {
            return Ok(false);
        };
        let Some(ending) = ending(&picture) else {
            return Ok(false);
        };
        let file = self.data.join(format!("event-picture.download.{ending}"));
        tokio::fs::write(&file, picture).await?;
        let found = Illustration {
            file: file.clone(),
            address: offer.address.clone(),
            credit: offer.credit.clone(),
        };
        let mut library = library.lock().await;
        let kept = library
            .illustrate(&history.story.id, &event.id, &found)
            .await;
        drop(library);
        tokio::fs::remove_file(file).await?;
        Ok(kept?)
    }
}

/// What was used and read during one look at one history.
struct Turn {
    /// The addresses of all pictures that were tried.
    used: HashSet<String>,
    /// What each page has. Many events name the same one.
    seen: HashMap<String, Option<Offer>>,
}

/// Not when the author gave it one, or when the TV shows the cover of a game for it.
fn wants_one(event: &Event) -> bool {
    let has_one = event
        .artifacts
        .iter()
        .any(|one| matches!(one.kind, ArtifactKind::Image | ArtifactKind::Page));
    !has_one && event.play_work_id.is_none() && event.category != Category::Release
}

/// The ending for the name of its file. `None` unless it is a picture that looks good next to text.
fn ending(picture: &[u8]) -> Option<&'static str> {
    let ending = match imagesize::image_type(picture).ok()? {
        imagesize::ImageType::Jpeg => "jpg",
        imagesize::ImageType::Png => "png",
        imagesize::ImageType::Webp => "webp",
        _ => return None,
    };
    let size = imagesize::blob_size(picture).ok()?;
    let is_large =
        size.width.min(size.height) >= SMALLEST.0 && size.width.max(size.height) >= SMALLEST.1;
    let is_a_strip = size.width > size.height * 3 || size.height > size.width * 2;
    (is_large && !is_a_strip).then_some(ending)
}

/// Its day, such as `2016-08-31`, unless only the month or year is known.
fn day(event: &Event) -> Option<&str> {
    (event.precision == Precision::Day)
        .then_some(event.date.as_deref())
        .flatten()
}

#[cfg(test)]
mod tests;
