//! What Steam's own store page asks about games, for many of them at once.

use std::collections::HashMap;

use domain::{About, Origin, Provider, Rating};
use library::{Asked, Library};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;

use super::{Facts, GENRES, LARGEST, PAUSE, description, filled, keep, numbered, percent};
use crate::Failure;
use crate::stores::{read, year_of};

const AT_ONCE: usize = 50;
/// Players choose its tags, and most of them say nothing about the kind of game.
const KINDS: [&str; 91] = [
    "Action",
    "Adventure",
    "RPG",
    "Strategy",
    "Simulation",
    "Racing",
    "Sports",
    "Puzzle",
    "Platformer",
    "Shooter",
    "Fighting",
    "Horror",
    "Survival",
    "Stealth",
    "MMORPG",
    "MOBA",
    "4X",
    "RTS",
    "FPS",
    "Casual",
    "Arcade",
    "Pinball",
    "Rhythm",
    "Metroidvania",
    "Roguelike",
    "Roguelite",
    "Action Roguelike",
    "Action RPG",
    "Action-Adventure",
    "Action RTS",
    "JRPG",
    "CRPG",
    "Strategy RPG",
    "Tactical RPG",
    "Party-Based RPG",
    "Hack and Slash",
    "Dungeon Crawler",
    "Tower Defense",
    "City Builder",
    "Colony Sim",
    "Farming Sim",
    "Life Sim",
    "Space Sim",
    "Immersive Sim",
    "Automobile Sim",
    "Dating Sim",
    "Walking Simulator",
    "Visual Novel",
    "Interactive Fiction",
    "Point & Click",
    "Hidden Object",
    "Card Game",
    "Board Game",
    "Deckbuilding",
    "Turn-Based Strategy",
    "Turn-Based Tactics",
    "Real Time Tactics",
    "Grand Strategy",
    "Wargame",
    "God Game",
    "Management",
    "Sandbox",
    "Survival Horror",
    "Psychological Horror",
    "Third-Person Shooter",
    "Top-Down Shooter",
    "Twin Stick Shooter",
    "Arena Shooter",
    "Boomer Shooter",
    "Looter Shooter",
    "Hero Shooter",
    "Extraction Shooter",
    "Rail Shooter",
    "Shoot 'Em Up",
    "Bullet Hell",
    "Beat 'em up",
    "2D Fighter",
    "3D Fighter",
    "2D Platformer",
    "3D Platformer",
    "Precision Platformer",
    "Puzzle Platformer",
    "Battle Royale",
    "Souls-like",
    "Party Game",
    "Combat Racing",
    "Combat Flight Simulator",
    "Flight",
    "Trivia",
    "Word Game",
    "Match 3",
];

#[derive(Debug, Deserialize)]
struct Answer<T> {
    response: T,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Items {
    store_items: Vec<Item>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Tags {
    tags: Vec<Tag>,
}

#[derive(Debug, Deserialize)]
struct Tag {
    tagid: u32,
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Item {
    /// 0 for a game that it does not know.
    appid: u32,
    basic_info: Info,
    release: Release,
    reviews: Reviews,
    categories: Categories,
    /// The one that the most players chose comes first.
    tagids: Vec<u32>,
    game_rating: Option<Age>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Info {
    short_description: String,
    developers: Vec<Named>,
    publishers: Vec<Named>,
}

#[derive(Debug, Deserialize)]
struct Named {
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Release {
    /// In seconds since 1970.
    steam_release_date: Option<i64>,
    original_release_date: Option<i64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Reviews {
    summary_filtered: Summary,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Summary {
    review_count: u32,
    percent_positive: u8,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Categories {
    supported_player_categoryids: Vec<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Age {
    rating: String,
    /// 1 is the ESRB, which it names in the United States.
    agency: u32,
}

impl Facts {
    pub(super) async fn ask_steam(&self, library: &Mutex<Library>) -> Result<(), Failure> {
        let games = numbered(library, Origin::Steam, Provider::Steam).await?;
        if games.is_empty() {
            return Ok(());
        }
        let request = self.client.get(&self.sites.steam_tags);
        let (_, tags) = read(request.query(&[("language", "english")]), LARGEST).await?;
        let tags: Answer<Tags> = serde_json::from_slice(&tags)?;
        let tags = tags.response.tags.into_iter();
        let tags: HashMap<u32, String> = tags.map(|tag| (tag.tagid, tag.name)).collect();
        for part in games.chunks(AT_ONCE) {
            let ids = part.iter().map(|game| game.external_id.parse::<u32>().ok());
            let ids: Vec<_> = ids.map(|id| json!({ "appid": id })).collect();
            let input = json!({
                "ids": ids,
                "context": {"language": "english", "country_code": "US"},
                "data_request": {"include_basic_info": true, "include_release": true,
                    "include_reviews": true, "include_ratings": true, "include_tag_count": 20},
            });
            let request = self.client.get(&self.sites.steam_details);
            let request = request.query(&[("input_json", input.to_string())]);
            let (_, items) = read(request, LARGEST).await?;
            let items: Answer<Items> = serde_json::from_slice(&items)?;
            let mut items = items.response.store_items;
            let answers = part.iter().map(|game| {
                let is_it = |item: &Item| item.appid.to_string() == game.external_id;
                let item = items.iter().position(is_it);
                Asked {
                    source: game.source.clone(),
                    about: item.and_then(|item| filled(about(items.swap_remove(item), &tags))),
                }
            });
            let answers = answers.collect();
            keep(library, Origin::Steam, answers).await?;
            tokio::time::sleep(PAUSE).await;
        }
        Ok(())
    }
}

fn about(item: Item, tags: &HashMap<u32, String>) -> About {
    let names = |list: Vec<Named>| list.into_iter().map(|one| one.name).collect();
    let has = |ids: &[u32]| {
        let categories = &item.categories.supported_player_categoryids;
        categories.iter().any(|id| ids.contains(id))
    };
    // From IStoreBrowseService/GetStoreCategories. Playing together has one number for each way to connect.
    let modes = [
        (has(&[2]), "Single-player"),
        (has(&[1, 27, 36, 37, 47, 49]), "Multi-player"),
        (has(&[9, 38, 39, 48]), "Co-op"),
    ];
    let release = &item.release;
    let first = [release.original_release_date, release.steam_release_date];
    // Some games have the number, and nothing in it.
    let first = first.into_iter().flatten().find(|date| *date != 0);
    let reviews = &item.reviews.summary_filtered;
    let rating = percent(f64::from(reviews.percent_positive), reviews.review_count);
    let genres = item.tagids.iter().filter_map(|id| tags.get(id));
    About {
        description: description(&item.basic_info.short_description),
        year: first.map(year_of),
        genres: genres
            .filter(|name| KINDS.contains(&name.as_str()))
            .take(GENRES)
            .cloned()
            .collect(),
        modes: modes
            .into_iter()
            .filter(|(is, _)| *is)
            .map(|(_, name)| name.to_owned())
            .collect(),
        age: item.game_rating.as_ref().and_then(age),
        ratings: rating
            .map(|percent| Rating {
                origin: Origin::Steam,
                percent,
                count: reviews.review_count,
            })
            .into_iter()
            .collect(),
        developers: names(item.basic_info.developers),
        publishers: names(item.basic_info.publishers),
        origins: Vec::new(),
    }
}

fn age(age: &Age) -> Option<String> {
    let name = match age.rating.as_str() {
        _ if age.agency != 1 => return None,
        "e" => "Everyone",
        "e10" => "Everyone 10+",
        "t" => "Teen",
        "m" => "Mature 17+",
        "ao" => "Adults Only",
        _ => return None,
    };
    Some(format!("ESRB {name}"))
}
