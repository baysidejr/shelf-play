//! Covers and wide pictures of games, from the stores that they came from. Nobody needs a key for them. Nothing
//! is sent but the store's own number of a game.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use domain::{Pictures, Provider};
use library::{Library, Shown};
use reqwest::Client;
use reqwest::redirect::Policy;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;

use crate::Failure;
use crate::choices;
use crate::log::Log;
use crate::stores::{known, read};

const ASKED: &str = "game-covers.json";
/// In seconds. A store may have a cover later for a game without one.
const ASK_AGAIN: u64 = 30 * 24 * 60 * 60;
const ANSWER: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(100);
const LARGEST_ANSWER: usize = 4 * 1024 * 1024;
const LARGEST_PICTURE: usize = 16 * 1024 * 1024;
/// Steam tells about so many games at once.
const AT_ONCE: usize = 50;

/// Where the stores answer, and the only places that pictures come from.
#[derive(Clone, Debug)]
pub struct CoverSites {
    pub gog_games: String,
    pub gog_pictures: String,
    pub steam_details: String,
    pub steam_pictures: String,
}

pub struct GameCovers {
    data: PathBuf,
    client: Client,
    sites: CoverSites,
}

#[derive(Default)]
struct Addresses {
    cover: Option<String>,
    backdrop: Option<String>,
}

impl GameCovers {
    pub fn new(data: &Path, sites: CoverSites) -> reqwest::Result<Self> {
        let client = Client::builder().timeout(ANSWER).redirect(Policy::none());
        Ok(Self {
            data: data.into(),
            client: client.build()?,
            sites,
        })
    }

    /// The caller can stop waiting at any time, and the next call goes on from there.
    pub async fn look(&self, library: &Mutex<Library>, log: &Log) {
        // The same choice as for what the stores say about a game.
        match choices::facts(&self.data) {
            Ok((true, _)) => {}
            Ok((false, _)) => return,
            Err(error) => return log.problem("choices.json", &error),
        }
        let missing = match library.lock().await.without_cover().await {
            Ok(missing) => missing,
            Err(error) => return log.problem("games without a cover", &error),
        };
        let asked = self.asked();
        let now = now();
        let of = |store: Provider| -> Vec<String> {
            let all = missing.iter().filter(|(provider, _)| *provider == store);
            all.map(|(_, id)| id.clone())
                // Tests and older versions have numbers that are none.
                .filter(|id| id.parse::<u32>().is_ok())
                .filter(|id| {
                    let last = asked.get(&key(store, id));
                    last.is_none_or(|last| now >= last.saturating_add(ASK_AGAIN))
                })
                .collect()
        };
        // One after the other, because they share the file with what was asked.
        if let Err(error) = self.look_at_gog(library, of(Provider::Gog)).await {
            log.problem("covers from GOG", error.as_ref());
        }
        if let Err(error) = self.look_at_steam(library, of(Provider::Steam)).await {
            log.problem("covers from Steam", error.as_ref());
        }
    }

    async fn look_at_gog(&self, library: &Mutex<Library>, ids: Vec<String>) -> Result<(), Failure> {
        #[derive(Deserialize)]
        struct Game {
            #[serde(rename = "_links", default)]
            links: Links,
        }
        #[derive(Default, Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        struct Links {
            box_art_image: Option<Link>,
            galaxy_background_image: Option<Link>,
            background_image: Option<Link>,
        }
        #[derive(Deserialize)]
        struct Link {
            href: Option<String>,
        }
        for id in ids {
            let address = format!("{}/{id}", self.sites.gog_games);
            let request = self.client.get(address).query(&[("locale", "en-US")]);
            let mut found = Addresses::default();
            if let Some((_, page)) = known(read(request, LARGEST_ANSWER).await)? {
                let links = serde_json::from_slice::<Game>(&page)?.links;
                let wide = links.galaxy_background_image.or(links.background_image);
                // GOG makes each picture in many sizes, and names the size after it.
                let sized = |link: Option<Link>, size: &str| {
                    let address = link?.href?;
                    let (name, _) = address.rsplit_once('.')?;
                    Some(format!("{name}{size}"))
                };
                found.cover = sized(links.box_art_image, "_glx_vertical_cover.webp");
                found.backdrop = sized(wide, "_1600.jpg");
            }
            self.show(library, Provider::Gog, &id, found).await?;
        }
        Ok(())
    }

    async fn look_at_steam(
        &self,
        library: &Mutex<Library>,
        ids: Vec<String>,
    ) -> Result<(), Failure> {
        #[derive(Deserialize)]
        struct Answer {
            response: Items,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Items {
            store_items: Vec<Item>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Item {
            appid: u32,
            assets: Assets,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Assets {
            /// Such as `steam/apps/413150/${FILENAME}?t=1`.
            asset_url_format: String,
            library_capsule: Option<String>,
            header: Option<String>,
            library_hero: Option<String>,
        }
        for part in ids.chunks(AT_ONCE) {
            let all: Vec<_> = part
                .iter()
                .filter_map(|id| Some(json!({"appid": id.parse::<u32>().ok()?})))
                .collect();
            let input = json!({
                "ids": all,
                "context": {"language": "english", "country_code": "US"},
                "data_request": {"include_assets": true},
            });
            let request = self.client.get(&self.sites.steam_details);
            let request = request.query(&[("input_json", input.to_string())]);
            let (_, answer) = read(request, LARGEST_ANSWER).await?;
            let answer: Answer = serde_json::from_slice(&answer)?;
            let items = answer.response.store_items.into_iter();
            let mut items: HashMap<String, Assets> = items
                .map(|item| (item.appid.to_string(), item.assets))
                .collect();
            for id in part {
                let assets = items.remove(id).unwrap_or_default();
                let picture = |file: Option<String>| {
                    let place = assets.asset_url_format.replace("${FILENAME}", &file?);
                    Some(format!("{}{place}", self.sites.steam_pictures))
                };
                // Old games have no cover in the shape of a box. The screens show all of a wide one.
                let found = Addresses {
                    cover: picture(assets.library_capsule.clone().or(assets.header.clone())),
                    backdrop: picture(assets.library_hero.clone()),
                };
                self.show(library, Provider::Steam, id, found).await?;
            }
        }
        Ok(())
    }

    async fn show(
        &self,
        library: &Mutex<Library>,
        provider: Provider,
        id: &str,
        found: Addresses,
    ) -> Result<(), Failure> {
        let pictures = Pictures {
            cover: self.fetch(found.cover, "game-cover").await?,
            backdrop: self.fetch(found.backdrop, "game-backdrop").await?,
        };
        let files = [pictures.cover.clone(), pictures.backdrop.clone()];
        let shown = Shown {
            provider,
            external_id: id.to_owned(),
            pictures,
        };
        library.lock().await.show_pictures(&[shown]).await?;
        for file in files.into_iter().flatten() {
            fs::remove_file(file)?;
        }
        let mut asked = self.asked();
        asked.insert(key(provider, id), now());
        let draft = self.data.join("game-covers.tmp");
        fs::write(&draft, serde_json::to_vec(&asked)?)?;
        fs::rename(draft, self.data.join(ASKED))?;
        tokio::time::sleep(PAUSE).await;
        Ok(())
    }

    /// `None` when there is no such picture.
    async fn fetch(&self, address: Option<String>, name: &str) -> Result<Option<PathBuf>, Failure> {
        // The stores say where their pictures are, but only their own places count.
        let places = [&self.sites.gog_pictures, &self.sites.steam_pictures];
        let Some(address) = address.filter(|address| {
            let mut places = places.iter();
            places.any(|place| address.starts_with(place.as_str()))
        }) else {
            return Ok(None);
        };
        let Some((kind, picture)) = known(read(self.client.get(address), LARGEST_PICTURE).await)?
        else {
            return Ok(None);
        };
        let ending = match kind.as_str() {
            "image/jpeg" => "jpg",
            "image/png" => "png",
            "image/webp" => "webp",
            _ => return Ok(None),
        };
        let file = self.data.join(format!("{name}.download.{ending}"));
        fs::write(&file, picture)?;
        Ok(Some(file))
    }

    /// Nothing is lost when the file is damaged, except for the time to ask again.
    fn asked(&self) -> BTreeMap<String, u64> {
        let text = fs::read(self.data.join(ASKED)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }
}

fn key(store: Provider, id: &str) -> String {
    format!("{}-{id}", store.as_str())
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
}
