//! What GOG and Steam have of a game and its expansions: when each came out, its box and its screenshots.

use domain::{Category, Event};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::time::sleep;

use super::{EventPictures, Offer, PAUSE, day};
use crate::stores::{Unread, day_of, known, read};

const LARGEST: usize = 4 * 1024 * 1024;
/// Some games sell hundreds of small things.
const EXPANSIONS: usize = 12;
/// They come out with a game, and show nothing of it.
const EXTRAS: [&str; 5] = [
    "soundtrack",
    "artbook",
    "art book",
    "wallpaper",
    "supporter",
];

/// A game or an expansion.
#[derive(Debug)]
struct Release {
    /// What an expansion adds to the title of its game, in small letters.
    name: Option<String>,
    /// Such as `2016-08-31`.
    day: Option<String>,
    cover: Option<Offer>,
    screenshots: Vec<Offer>,
}

#[derive(Debug, Default)]
pub struct Shelf(Vec<Release>);

impl Shelf {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The boxes of what came out that day, and of the expansion that an event is about.
    pub fn sold_for(&self, event: &Event) -> impl Iterator<Item = &Offer> {
        let on_day = self.0.iter().filter(|release| {
            let day = day(event);
            day.is_some() && release.day.as_deref() == day
        });
        let text = format!("{} {}", event.title, event.summary).to_lowercase();
        let is_named = move |release: &&Release| {
            let name = release.name.as_ref();
            event.category == Category::Expansion && name.is_some_and(|name| text.contains(name))
        };
        let named = self.0.iter().filter(is_named);
        on_day.chain(named).filter_map(|one| one.cover.as_ref())
    }

    /// Those of the game, and then of the expansions that were out by then.
    pub fn screenshots_for(&self, event: &Event) -> impl Iterator<Item = &Offer> {
        let date = event.date.clone().unwrap_or_default();
        let is_out = move |release: &&Release| {
            let day = release.day.as_deref().unwrap_or("9999");
            // `2017` and `2017-11` can be before the day, so they don't count.
            release.name.is_none() || (!date.is_empty() && day <= date.as_str())
        };
        self.0
            .iter()
            .filter(is_out)
            .flat_map(|release| &release.screenshots)
    }
}

/// `titan` of `Quest: Titan`, for an expansion of `Quest`. Short words could stand in any text.
fn name(title: &str, game: &str) -> Option<String> {
    let after = |sign| title.rsplit_once(sign).map(|(_, name)| name);
    let own = title.strip_prefix(game).or_else(|| after(": "));
    let own = own.or_else(|| after(" - ")).unwrap_or(title);
    let own = own.trim_matches(|sign: char| !sign.is_alphanumeric());
    (own.chars().count() > 4).then(|| own.to_lowercase())
}

fn is_extra(title: &str) -> bool {
    let title = title.to_lowercase();
    EXTRAS.iter().any(|extra| title.contains(extra))
}

fn offer(what: &str, store: &str, address: String) -> Offer {
    Offer {
        address,
        credit: format!("{what} from {store}"),
        is_from_store: true,
    }
}

#[derive(Debug, Deserialize)]
struct GogGame {
    #[serde(rename = "_embedded")]
    parts: Parts,
    #[serde(rename = "_links", default)]
    links: Links,
}

#[derive(Debug, Deserialize)]
struct Parts {
    product: Product,
    #[serde(default)]
    screenshots: Vec<Screenshot>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    title: String,
    global_release_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Screenshot {
    #[serde(rename = "_links")]
    links: Itself,
}

#[derive(Debug, Deserialize)]
struct Itself {
    #[serde(rename = "self")]
    itself: Link,
}

#[derive(Debug, Deserialize)]
struct Link {
    href: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Links {
    box_art_image: Option<Link>,
    /// Its expansions.
    is_required_by_games: Vec<Link>,
}

#[derive(Debug, Deserialize)]
struct Answer {
    response: Items,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Items {
    store_items: Vec<Item>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Item {
    appid: u32,
    name: String,
    release: When,
    assets: Assets,
    screenshots: Shots,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct When {
    /// In seconds since 1970.
    steam_release_date: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Assets {
    /// Such as `steam/apps/20/${FILENAME}?t=1`.
    asset_url_format: String,
    main_capsule: Option<String>,
    header: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Shots {
    all_ages_screenshots: Vec<Shot>,
}

#[derive(Debug, Deserialize)]
struct Shot {
    filename: String,
}

impl EventPictures {
    pub(super) async fn gog(&self, number: &str, shelf: &mut Shelf) -> Result<(), Unread> {
        let Some(game) = self.gog_game(number).await? else {
            return Ok(());
        };
        let title = game.parts.product.title.clone();
        let expansions = game.links.is_required_by_games.iter();
        let expansions: Vec<_> = expansions.filter_map(number_in).take(EXPANSIONS).collect();
        shelf.0.push(on_gog(game, None));
        for number in expansions {
            let Some(one) = self.gog_game(&number).await? else {
                continue;
            };
            let own = &one.parts.product.title;
            if !is_extra(own) {
                let name = name(own, &title);
                shelf.0.push(on_gog(one, Some(name.unwrap_or_default())));
            }
        }
        Ok(())
    }

    async fn gog_game(&self, number: &str) -> Result<Option<GogGame>, Unread> {
        let address = format!("{}/{number}", self.sites.gog_games);
        self.ask(&address, &[("locale", "en-US")]).await
    }

    pub(super) async fn steam(&self, number: &str, shelf: &mut Shelf) -> Result<(), Unread> {
        let query = [("appids", number), ("filters", "basic")];
        let page: Option<Value> = self.ask(&self.sites.steam_apps, &query).await?;
        let expansions = page.as_ref().map(|page| &page[number]["data"]["dlc"]);
        let expansions = expansions.and_then(Value::as_array).into_iter().flatten();
        let ids = expansions.filter_map(Value::as_u64).take(EXPANSIONS);
        let ids = number.parse().into_iter().chain(ids);
        let ids: Vec<_> = ids.map(|id: u64| json!({ "appid": id })).collect();
        let input = json!({
            "ids": ids,
            "context": {"language": "english", "country_code": "US"},
            "data_request": {"include_release": true, "include_assets": true, "include_screenshots": true},
        });
        let query = [("input_json", input.to_string())];
        let query = query
            .each_ref()
            .map(|(name, value)| (*name, value.as_str()));
        let answer: Option<Answer> = self.ask(&self.sites.steam_details, &query).await?;
        let mut items = answer.map_or_else(Vec::new, |answer| answer.response.store_items);
        // They come in any order.
        items.retain(|item| item.appid != 0 && !is_extra(&item.name));
        items.sort_by_key(|item| item.appid.to_string() != number);
        let Some(game) = items
            .first()
            .filter(|item| item.appid.to_string() == number)
        else {
            return Ok(());
        };
        let title = game.name.clone();
        for (index, item) in items.into_iter().enumerate() {
            let name = (index > 0).then(|| name(&item.name, &title).unwrap_or_default());
            shelf.0.push(self.on_steam(item, name));
        }
        Ok(())
    }

    fn on_steam(&self, item: Item, name: Option<String>) -> Release {
        let place = &self.sites.steam_pictures;
        let cover = item.assets.main_capsule.or(item.assets.header);
        let cover = cover.map(|file| {
            let file = item.assets.asset_url_format.replace("${FILENAME}", &file);
            offer("Artwork", "Steam", format!("{place}{file}"))
        });
        let shots = item.screenshots.all_ages_screenshots.into_iter();
        let shots = shots.map(|shot| {
            let address = format!("{place}{}", shot.filename);
            offer("Screenshot", "Steam", address)
        });
        let date = item.release.steam_release_date.filter(|date| *date != 0);
        Release {
            name,
            day: date.map(|date| {
                let (year, month, day) = day_of(date);
                format!("{year}-{month:02}-{day:02}")
            }),
            cover,
            screenshots: shots.collect(),
        }
    }

    /// `None` when the store does not know it.
    async fn ask<T: DeserializeOwned>(
        &self,
        address: &str,
        query: &[(&str, &str)],
    ) -> Result<Option<T>, Unread> {
        sleep(PAUSE).await;
        let request = self.client.get(address).query(query);
        let answer = known(read(request, LARGEST).await)?;
        Ok(answer
            .map(|(_, page)| serde_json::from_slice(&page))
            .transpose()?)
    }
}

/// `7` of `https://api.gog.com/v2/games/7?locale=en-US`.
fn number_in(link: &Link) -> Option<String> {
    let path = link.href.split('?').next()?;
    let number = path.rsplit('/').next()?;
    number.parse::<u32>().ok().map(|number| number.to_string())
}

fn on_gog(game: GogGame, name: Option<String>) -> Release {
    let cover = game.links.box_art_image;
    let shots = game.parts.screenshots.into_iter().map(|shot| {
        let address = shot.links.itself.href.replace("{formatter}", "1600");
        offer("Screenshot", "GOG", address)
    });
    let day = game.parts.product.global_release_date;
    Release {
        name,
        // `2017-11-17T00:00:00+01:00`, in the time of the publisher.
        day: day.and_then(|date| date.get(..10).map(str::to_owned)),
        cover: cover.map(|cover| offer("Box art", "GOG", cover.href)),
        screenshots: shots.collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_expansion_has_a_name_of_its_own() {
        let game = "Lantern";
        assert_eq!(name("Lantern: Undersea", game), Some("undersea".into()));
        assert_eq!(
            name("Lantern HD - Frost", "Lantern 2"),
            Some("frost".into())
        );
        assert_eq!(name("Lantern II", game), None, "that is in many words");
        assert!(is_extra("Lantern Original Soundtrack"));
    }
}
