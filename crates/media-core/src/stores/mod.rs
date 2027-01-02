//! What GOG and Steam sell, as one shop. It asks what their own store pages ask, without a key and without
//! saying who asks. Signing in, the cart and paying happen on the stores' pages, in a window of their own.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex as Quick, MutexGuard};
use std::time::{Duration, Instant};

use contracts::{StoreGame, StoreName, StoreOffer, StorePage, StorePrice, StoreShelf};
use domain::Id;
use reqwest::{Client, StatusCode, redirect::Policy};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout_at;

mod country;
mod gog;
mod steam;
pub(crate) mod titles;
mod visits;

pub use country::{Country, countries, country, usual_country};
pub use visits::{VisitError, Visits};

use crate::vault::Vault;
use titles::{same_maker, same_title};

const ANSWER: Duration = Duration::from_secs(10);
/// A person waits for a page this long at most. What is not known by then is asked for again.
const PATIENCE: Duration = Duration::from_secs(6);
const AT_ONCE: usize = 6;
const GAMES: u32 = 24;
/// Enough to get past the soundtracks and extras with the name of a game.
const CANDIDATES: u32 = 20;
/// Prices change once a day. The cart always has the real one.
const FRESH: Duration = Duration::from_secs(20 * 60);
const KEPT: usize = 2_000;
/// After a store said that it was asked too often.
const REST: Duration = Duration::from_secs(60);
const LARGEST_LIST: usize = 8 * 1024 * 1024;
const LARGEST_PICTURE: usize = 8 * 1024 * 1024;
const PICTURE: &str = "store-";

/// Where the stores answer. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct StoreSites {
    pub gog_catalog: String,
    /// What the address of each game starts with.
    pub gog_pages: String,
    pub gog_cart: String,
    pub gog_pictures: String,
    pub steam_lists: String,
    pub steam_details: String,
    pub steam_pages: String,
    pub steam_cart: String,
    pub steam_pictures: String,
}

impl Default for StoreSites {
    fn default() -> Self {
        let steam = "https://store.steampowered.com";
        let details = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
        Self {
            gog_catalog: "https://catalog.gog.com/v1/catalog".into(),
            gog_pages: "https://www.gog.com/".into(),
            gog_cart: "https://www.gog.com/en/checkout".into(),
            gog_pictures: "https://images.gog-statics.com/".into(),
            steam_lists: format!("{steam}/search/results/"),
            steam_details: details.into(),
            steam_pages: steam.into(),
            steam_cart: format!("{steam}/cart/"),
            steam_pictures: "https://shared.fastly.steamstatic.com/store_item_assets/".into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Unread {
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("the answer is too long")]
    TooLong,
    #[error("the store wants a rest")]
    Rests,
}

/// What one store is asked for.
struct Wanted {
    shelf: StoreShelf,
    query: String,
    /// Only games with this title.
    title: Option<String>,
    /// From 1.
    page: u32,
    count: u32,
    country: &'static Country,
}

impl Wanted {
    fn fits(&self, title: &str) -> bool {
        self.title
            .as_ref()
            .is_none_or(|wanted| same_title(wanted, title))
    }
}

/// A price that can be compared with another one in the same money.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Money {
    cents: i64,
    /// Steam does not name the money, so the sign in the written price has to do.
    sign: String,
}

impl Money {
    fn new(cents: i64, written: &str) -> Self {
        let sign: String = written
            .chars()
            .filter(|sign| {
                !sign.is_ascii_digit() && !sign.is_whitespace() && !".,-".contains(*sign)
            })
            .collect();
        let sign = match sign.as_str() {
            "CDN$" => "C$".into(),
            _ => sign,
        };
        Self { cents, sign }
    }
}

/// A game in one store.
#[derive(Clone, Debug)]
struct Found {
    store: StoreName,
    id: String,
    /// What its button for the cart is called. `None` when there is no such button.
    item: Option<String>,
    title: String,
    art: Option<String>,
    backdrop: Option<String>,
    summary: Option<String>,
    year: Option<i32>,
    developers: Vec<String>,
    publishers: Vec<String>,
    price: Option<StorePrice>,
    money: Option<Money>,
    systems: Vec<String>,
    page: String,
}

/// The same title is not enough: two studios can choose the same name.
fn is_same(one: &Found, other: &Found) -> bool {
    let years = one.year.zip(other.year);
    let title = |game: &Found| titles::without_year(&game.title, game.year).to_owned();
    let makers = |game: &Found| [game.developers.clone(), game.publishers.clone()].concat();
    same_title(&title(one), &title(other))
        && (years.is_some_and(|(one, other)| (one - other).abs() <= 1)
            || same_maker(&makers(one), &makers(other)))
}

/// Of a time in seconds since 1970.
pub(crate) fn year_of(seconds: i64) -> i32 {
    day_of(seconds).0
}

/// The year, month and day of a time in seconds since 1970.
pub(crate) fn day_of(seconds: i64) -> (i32, i64, i64) {
    // Days since the start of a March, so that the day of a leap year comes last.
    let days = seconds.div_euclid(24 * 60 * 60) + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let in_year = day - (365 * year + year / 4 - year / 100);
    let after_new_year = i64::from(in_year >= 306);
    let month = (5 * in_year + 2) / 153;
    let day = in_year - (153 * month + 2) / 5 + 1;
    let year = i32::try_from(year + era * 400 + after_new_year).unwrap_or(0);
    (year, (month + 2) % 12 + 1, day)
}

type List = Arc<(Vec<Found>, bool)>;

/// What a person can open, and what was asked lately.
#[derive(Default)]
struct Memory {
    lists: HashMap<String, (Instant, List)>,
    offers: HashMap<(StoreName, String), (String, Option<String>)>,
    pictures: HashMap<Id, String>,
    resting: HashMap<StoreName, Instant>,
}

struct Shop {
    client: Client,
    sites: StoreSites,
    memory: Quick<Memory>,
    turns: Semaphore,
}

impl Shop {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().expect("nothing panics with this lock")
    }

    async fn ask<T: DeserializeOwned>(
        &self,
        address: &str,
        query: &[(&str, String)],
    ) -> Result<T, Unread> {
        let request = self.client.get(address).query(query);
        let (_, bytes) = read(request, LARGEST_LIST).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn list(&self, store: StoreName, wanted: &Wanted) -> Result<List, Unread> {
        let name = format!(
            "{store:?} {:?} {} {} {} {:?} {}",
            wanted.shelf,
            wanted.country.code,
            wanted.page,
            wanted.count,
            wanted.title,
            wanted.query
        );
        {
            let memory = self.memory();
            if let Some((_, list)) = memory
                .lists
                .get(&name)
                .filter(|(since, _)| since.elapsed() < FRESH)
            {
                return Ok(list.clone());
            }
            if memory
                .resting
                .get(&store)
                .is_some_and(|until| *until > Instant::now())
            {
                return Err(Unread::Rests);
            }
        }
        let answer = {
            let _turn = self.turns.acquire().await.expect("it is never closed");
            match store {
                StoreName::Gog => gog::list(self, wanted).await,
                StoreName::Steam => steam::list(self, wanted).await,
            }
        };
        let mut memory = self.memory();
        if let Err(Unread::Http(error)) = &answer
            && matches!(
                error.status(),
                Some(StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN)
            )
        {
            memory.resting.insert(store, Instant::now() + REST);
        }
        let list = Arc::new(answer?);
        for game in &list.0 {
            let place = (game.page.clone(), game.item.clone());
            memory.offers.insert((store, game.id.clone()), place);
            for address in [&game.art, &game.backdrop].into_iter().flatten() {
                memory.pictures.insert(picture_id(address), address.clone());
            }
        }
        if memory.lists.len() >= KEPT {
            memory.lists.retain(|_, (since, _)| since.elapsed() < FRESH);
        }
        if memory.lists.len() < KEPT {
            memory.lists.insert(name, (Instant::now(), list.clone()));
        }
        Ok(list)
    }

    /// The same game in another store, if that sells it.
    async fn look_for(
        &self,
        game: &Found,
        store: StoreName,
        country: &'static Country,
    ) -> Result<Option<Found>, Unread> {
        let wanted = Wanted {
            shelf: StoreShelf::Search,
            query: titles::to_search(titles::without_year(&game.title, game.year)),
            title: Some(game.title.clone()),
            page: 1,
            count: CANDIDATES,
            country,
        };
        let list = self.list(store, &wanted).await?;
        Ok(best(game, &list.0).cloned())
    }
}

/// The nearest year counts when a store has an old game and its remake under one name.
fn best<'a>(game: &Found, candidates: &'a [Found]) -> Option<&'a Found> {
    let fits = candidates.iter().filter(|other| is_same(game, other));
    fits.min_by_key(|other| {
        let years = game.year.zip(other.year);
        years.map_or(1_000, |(one, other)| (one - other).abs())
    })
}

/// Reads at most `largest` bytes. The address can hold what somebody typed, so it stays out of every error.
pub(crate) async fn read(
    request: reqwest::RequestBuilder,
    largest: usize,
) -> Result<(String, Vec<u8>), Unread> {
    let answer = request.send().await;
    let answer = answer.and_then(reqwest::Response::error_for_status);
    let mut answer = answer.map_err(reqwest::Error::without_url)?;
    let kind = answer.headers().get(reqwest::header::CONTENT_TYPE);
    let kind = kind
        .and_then(|kind| kind.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let mut bytes = Vec::new();
    while let Some(part) = answer.chunk().await.map_err(reqwest::Error::without_url)? {
        bytes.extend_from_slice(&part);
        if bytes.len() > largest {
            return Err(Unread::TooLong);
        }
    }
    Ok((kind, bytes))
}

/// A game that a site does not know is an answer too.
pub(crate) fn known<T>(answer: Result<T, Unread>) -> Result<Option<T>, Unread> {
    match answer {
        Err(Unread::Http(error)) if error.status() == Some(StatusCode::NOT_FOUND) => Ok(None),
        answer => answer.map(Some),
    }
}

fn picture_id(address: &str) -> Id {
    let digest = Sha256::digest(address.as_bytes());
    let digest: String = digest[..20]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Id::try_from(format!("{PICTURE}{digest}")).expect("it is short and plain")
}

/// What somebody looks at.
#[derive(Clone, Debug)]
pub struct Look {
    pub stores: Vec<StoreName>,
    pub shelf: StoreShelf,
    pub query: String,
    /// From 1.
    pub page: u32,
    pub country: &'static Country,
}

pub struct Stores {
    shop: Arc<Shop>,
    pub visits: Visits,
}

impl Stores {
    pub fn new(
        data: &Path,
        sites: StoreSites,
        vault: Arc<Vault>,
        window: Option<Vec<OsString>>,
    ) -> reqwest::Result<Self> {
        // An answer that leads elsewhere is not from the store.
        let client = Client::builder().timeout(ANSWER).redirect(Policy::none());
        Ok(Self {
            shop: Arc::new(Shop {
                client: client.build()?,
                sites,
                memory: Quick::default(),
                turns: Semaphore::new(AT_ONCE),
            }),
            visits: Visits::new(data, vault, window),
        })
    }

    /// Games of the stores that were asked for. With more than one, each game says what it costs in all.
    pub async fn page(&self, look: &Look) -> StorePage {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        let count = GAMES / u32::try_from(look.stores.len().max(1)).unwrap_or(1);
        let mut asked = JoinSet::new();
        for (place, store) in look.stores.iter().copied().enumerate() {
            let shop = self.shop.clone();
            let wanted = Wanted {
                shelf: look.shelf,
                query: look.query.clone(),
                title: None,
                page: look.page,
                count,
                country: look.country,
            };
            asked.spawn(async move { (place, shop.list(store, &wanted).await) });
        }
        let mut lists = vec![None; look.stores.len()];
        while let Ok(Some(answer)) = timeout_at(deadline, asked.join_next()).await {
            if let Ok((place, Ok(list))) = answer {
                lists[place] = Some(list);
            }
        }
        asked.detach_all();
        let silent = look
            .stores
            .iter()
            .zip(&lists)
            .filter(|(_, list)| list.is_none());
        let silent: Vec<StoreName> = silent.map(|(store, _)| *store).collect();
        let more = lists.iter().flatten().any(|list| list.1);
        let mut games = mix(lists.iter().flatten().map(|list| list.0.as_slice()));
        let unknown = self.compare(&mut games, look, deadline).await;
        StorePage {
            games: games
                .iter()
                .zip(unknown)
                .map(|(game, unknown)| shown(game, unknown))
                .collect(),
            next: more.then_some(look.page + 1),
            silent,
        }
    }

    /// Looks for each game in the stores that did not list it. Returns the stores that did not say.
    async fn compare(
        &self,
        games: &mut [Vec<Found>],
        look: &Look,
        deadline: tokio::time::Instant,
    ) -> Vec<Vec<StoreName>> {
        let mut unknown = vec![Vec::new(); games.len()];
        let mut asked = JoinSet::new();
        for (place, game) in games.iter().enumerate() {
            for store in look.stores.iter().copied() {
                if game.iter().any(|offer| offer.store == store) {
                    continue;
                }
                unknown[place].push(store);
                let (shop, first, country) = (self.shop.clone(), game[0].clone(), look.country);
                asked.spawn(
                    async move { (place, store, shop.look_for(&first, store, country).await) },
                );
            }
        }
        while let Ok(Some(answer)) = timeout_at(deadline, asked.join_next()).await {
            let Ok((place, store, Ok(found))) = answer else {
                continue;
            };
            unknown[place].retain(|other| *other != store);
            games[place].extend(found);
        }
        // They go on, so the answers are there when somebody asks for the page again.
        asked.detach_all();
        unknown
    }

    /// A picture that one of the pages named, and its type. `None` when it can't be read.
    pub async fn picture(&self, id: &Id) -> Option<(String, Vec<u8>)> {
        let address = self.shop.memory().pictures.get(id).cloned()?;
        let sites = &self.shop.sites;
        // The stores say where their pictures are, but only their own places count.
        let known = [&sites.gog_pictures, &sites.steam_pictures];
        if !known
            .iter()
            .any(|place| address.starts_with(place.as_str()))
        {
            return None;
        }
        let (kind, bytes) = read(self.shop.client.get(address), LARGEST_PICTURE)
            .await
            .ok()?;
        ["image/jpeg", "image/png", "image/webp"]
            .contains(&kind.as_str())
            .then_some((kind, bytes))
    }

    pub fn is_picture(id: &Id) -> bool {
        id.as_str().starts_with(PICTURE)
    }

    /// Opens the store itself: with a game for the cart, or with the cart. `None` for an offer that no page had.
    pub async fn visit(
        &self,
        store: StoreName,
        id: Option<&str>,
    ) -> Option<Result<tokio::process::Child, VisitError>> {
        let sites = &self.shop.sites;
        let cart = match store {
            StoreName::Gog => &sites.gog_cart,
            StoreName::Steam => &sites.steam_cart,
        };
        let offer = match id {
            Some(id) => {
                let offer = (store, id.to_owned());
                Some(self.shop.memory().offers.get(&offer).cloned()?)
            }
            None => None,
        };
        Some(self.visits.open(store, cart, offer).await)
    }
}

/// One from each list in turn, so that no store comes first. The same game comes once.
fn mix<'a>(lists: impl Iterator<Item = &'a [Found]>) -> Vec<Vec<Found>> {
    let lists: Vec<&[Found]> = lists.collect();
    let longest = lists.iter().map(|list| list.len()).max().unwrap_or(0);
    let mut games: Vec<Vec<Found>> = Vec::new();
    let mut seen = HashSet::new();
    for place in 0..longest {
        for game in lists.iter().filter_map(|list| list.get(place)) {
            if !seen.insert((game.store, game.id.clone())) {
                continue;
            }
            let same = games.iter_mut().find(|other| {
                other.iter().all(|other| other.store != game.store) && is_same(&other[0], game)
            });
            match same {
                Some(other) => other.push(game.clone()),
                None => games.push(vec![game.clone()]),
            }
        }
    }
    games
}

fn shown(offers: &[Found], unknown: Vec<StoreName>) -> StoreGame {
    let first = &offers[0];
    let mut sorted: Vec<&Found> = offers.iter().collect();
    // The same place on every game, so that a person finds each price at once.
    sorted.sort_by_key(|offer| offer.store);
    let maker = |offer: &Found| {
        offer
            .developers
            .first()
            .or(offer.publishers.first())
            .cloned()
    };
    let picture = |of: fn(&Found) -> Option<&str>| offers.iter().find_map(of).map(picture_id);
    StoreGame {
        title: first.title.trim().to_owned(),
        art: picture(|offer| offer.art.as_deref()),
        backdrop: picture(|offer| offer.backdrop.as_deref()),
        summary: offers.iter().find_map(|offer| offer.summary.clone()),
        year: offers.iter().filter_map(|offer| offer.year).min(),
        made_by: offers.iter().find_map(maker),
        lowest: lowest(&sorted),
        offers: sorted
            .into_iter()
            .map(|offer| StoreOffer {
                store: offer.store,
                id: offer.id.clone(),
                price: offer.price.clone(),
                systems: offer.systems.clone(),
                year: offer.year,
                owned: None,
            })
            .collect(),
        unknown,
    }
}

fn lowest(offers: &[&Found]) -> Option<StoreName> {
    let prices: Option<Vec<&Money>> = offers.iter().map(|offer| offer.money.as_ref()).collect();
    let prices = prices.filter(|prices| prices.len() > 1)?;
    if prices.iter().any(|price| price.sign != prices[0].sign) {
        return None;
    }
    let least = prices.iter().map(|price| price.cents).min()?;
    let mut cheap = offers
        .iter()
        .zip(&prices)
        .filter(|(_, price)| price.cents == least);
    let one = cheap.next()?.0.store;
    cheap.next().is_none().then_some(one)
}

#[cfg(test)]
mod tests;
