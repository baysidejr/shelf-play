//! What GOG's own pages say about a game. Its catalog has the ratings, and can only be searched.

use domain::{About, Origin, Provider, Rating};
use library::{Asked, Library};
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{
    Facts, GENRES, LARGEST, PAUSE, description, filled, keep, known, numbered, percent, year,
};
use crate::Failure;
use crate::stores::{Unread, read, titles};

#[derive(Debug, Deserialize)]
struct Game {
    #[serde(default)]
    description: Option<String>,
    #[serde(rename = "_embedded")]
    parts: Parts,
    #[serde(rename = "_links", default)]
    links: Links,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Links {
    /// Packs. GOG sells some games only as one, and rates that one.
    #[serde(default)]
    is_included_in_games: Vec<Pack>,
}

#[derive(Debug, Deserialize)]
struct Pack {
    id: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Parts {
    product: Product,
    #[serde(default)]
    developers: Vec<Named>,
    #[serde(default)]
    publishers: Vec<Named>,
    /// Its genres.
    #[serde(default)]
    tags: Vec<Genre>,
    #[serde(default)]
    features: Vec<Named>,
    esrb_rating: Option<Esrb>,
    pegi_rating: Option<Pegi>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    title: String,
    /// The first release anywhere. GOG's own date can be decades later.
    global_release_date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Named {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Genre {
    name: String,
    #[serde(default)]
    level: u32,
}

#[derive(Debug, Deserialize)]
struct Esrb {
    category: Option<Named>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pegi {
    age_rating: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct Catalog {
    products: Vec<Listed>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    id: String,
    #[serde(default)]
    title: String,
    /// Tenths of a star, of five stars.
    #[serde(default)]
    reviews_rating: u32,
    #[serde(default)]
    reviews_count: u32,
}

impl Facts {
    pub(super) async fn ask_gog(&self, library: &Mutex<Library>) -> Result<(), Failure> {
        for game in numbered(library, Origin::Gog, Provider::Gog).await? {
            let about = self.gog_game(&game.external_id).await?;
            let source = game.source;
            keep(library, Origin::Gog, vec![Asked { source, about }]).await?;
            tokio::time::sleep(PAUSE).await;
        }
        Ok(())
    }

    async fn gog_game(&self, id: &str) -> Result<Option<About>, Failure> {
        let address = format!("{}/{id}", self.sites.gog_games);
        let request = self.client.get(address).query(&[("locale", "en-US")]);
        let Some((_, page)) = known(read(request, LARGEST).await)? else {
            return Ok(None);
        };
        let game: Game = serde_json::from_slice(&page)?;
        let rating = self.gog_rating(id, &game).await?;
        Ok(filled(about(game, rating)))
    }

    async fn gog_rating(&self, id: &str, game: &Game) -> Result<Option<Rating>, Unread> {
        let title = &game.parts.product.title;
        let query = [
            ("query", format!("like:{}", titles::to_search(title))),
            ("limit", "20".into()),
            ("order", "desc:score".into()),
            ("locale", "en-US".into()),
            ("countryCode", "US".into()),
            ("currencyCode", "USD".into()),
        ];
        let request = self.client.get(&self.sites.gog_catalog).query(&query);
        let (_, list) = read(request, LARGEST).await?;
        let list: Catalog = serde_json::from_slice(&list)?;
        let packs = &game.links.is_included_in_games;
        // A pack with another title rates its other games, too.
        let is_its_pack = |one: &Listed| {
            packs.iter().any(|pack| pack.id.to_string() == one.id)
                && titles::same_title(&one.title, title)
        };
        let products = &list.products;
        let listed = products.iter().find(|one| one.id == id);
        let listed = listed.or_else(|| products.iter().find(|one| is_its_pack(one)));
        Ok(listed.and_then(|one| {
            Some(Rating {
                origin: Origin::Gog,
                percent: percent(f64::from(one.reviews_rating) * 2.0, one.reviews_count)?,
                count: one.reviews_count,
            })
        }))
    }
}

fn about(game: Game, rating: Option<Rating>) -> About {
    let mut parts = game.parts;
    parts.tags.sort_by_key(|genre| genre.level);
    let names = |list: Vec<Named>| list.into_iter().map(|one| one.name).collect::<Vec<_>>();
    let features = names(parts.features);
    let modes = ["Single-player", "Multi-player", "Co-op"];
    let esrb = parts.esrb_rating.and_then(|esrb| esrb.category);
    let esrb = esrb.map(|category| format!("ESRB {}", category.name));
    let pegi = parts.pegi_rating.and_then(|pegi| pegi.age_rating);
    About {
        description: game.description.as_deref().and_then(description),
        year: parts.product.global_release_date.as_deref().and_then(year),
        developers: names(parts.developers),
        publishers: names(parts.publishers),
        genres: parts
            .tags
            .into_iter()
            .map(|genre| genre.name)
            .take(GENRES)
            .collect(),
        modes: modes
            .into_iter()
            .filter(|mode| features.iter().any(|feature| feature == mode))
            .map(str::to_owned)
            .collect(),
        age: esrb.or_else(|| pegi.map(|age| format!("PEGI {age}"))),
        ratings: rating.into_iter().collect(),
        origins: Vec::new(),
    }
}
