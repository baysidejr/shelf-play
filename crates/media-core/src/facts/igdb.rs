//! IGDB, a collection of facts that belongs to Twitch. The owner needs the ID and the secret of an app of
//! their own there. See <https://api-docs.igdb.com/>.

use std::collections::HashMap;

use contracts::KeyName;
use domain::{About, Origin, Provider, Rating};
use library::{Asked, Library, Unknown};
use reqwest::{Client, RequestBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

use super::{
    Facts, GENRES, LARGEST, PAUSE, description, filled, is_number, keep, percent, unknown,
};
use crate::Failure;
use crate::stores::{read, titles, year_of};

const AT_ONCE: usize = 100;
/// Windows and DOS.
const PLATFORMS: &str = "(6,13)";
const FIELDS: [&str; 10] = [
    "name",
    "summary",
    "first_release_date",
    "genres.name",
    "game_modes.name",
    "aggregated_rating",
    "aggregated_rating_count",
    "involved_companies.company.name",
    "involved_companies.developer",
    "involved_companies.publisher",
];

#[derive(Deserialize)]
struct Token {
    access_token: String,
}

/// A game of a store, as IGDB links to it.
#[derive(Debug, Deserialize)]
struct Link {
    uid: String,
    game: Option<Game>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Game {
    name: String,
    summary: String,
    /// In seconds since 1970.
    first_release_date: Option<i64>,
    genres: Vec<Named>,
    game_modes: Vec<Named>,
    /// What critics gave, of 100.
    aggregated_rating: f64,
    aggregated_rating_count: u32,
    involved_companies: Vec<Company>,
}

#[derive(Clone, Debug, Deserialize)]
struct Named {
    name: String,
}

#[derive(Clone, Debug, Deserialize)]
struct Company {
    company: Named,
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    publisher: bool,
}

/// Asks for a pass that is good for some weeks. `None` when the key is not an ID and a secret.
pub fn sign_in(client: &Client, address: &str, key: &str) -> Option<RequestBuilder> {
    let (id, secret) = key.split_once(':')?;
    // In the address it could end up in the logs of others.
    let text = |text: &str| text.bytes().all(|sign| sign.is_ascii_alphanumeric());
    if !text(id) || !text(secret) {
        return None;
    }
    let form = format!("client_id={id}&client_secret={secret}&grant_type=client_credentials");
    let request = client.post(address).body(form);
    Some(request.header("Content-Type", "application/x-www-form-urlencoded"))
}

/// Somebody who may ask.
struct Pass<'a> {
    facts: &'a Facts,
    id: String,
    token: String,
}

impl Pass<'_> {
    async fn ask<T: DeserializeOwned>(&self, what: &str, query: String) -> Result<T, Failure> {
        // They allow four requests in a second.
        tokio::time::sleep(PAUSE).await;
        let request = self
            .facts
            .client
            .post(format!("{}/{what}", self.facts.sites.igdb));
        let request = request.header("Client-ID", &self.id);
        let request = request.bearer_auth(&self.token).body(query);
        let (_, answer) = read(request, LARGEST).await?;
        Ok(serde_json::from_slice(&answer)?)
    }

    /// The games with these numbers in a store.
    async fn numbered(
        &self,
        store: u32,
        numbers: &[&str],
    ) -> Result<HashMap<String, Game>, Failure> {
        if numbers.is_empty() {
            return Ok(HashMap::new());
        }
        let fields: Vec<_> = FIELDS.iter().map(|name| format!("game.{name}")).collect();
        let numbers: Vec<_> = numbers.iter().map(|one| format!("\"{one}\"")).collect();
        let query = format!(
            "fields uid,{}; where external_game_source = {store} & uid = ({}); limit 500;",
            fields.join(","),
            numbers.join(",")
        );
        let links: Vec<Link> = self.ask("external_games", query).await?;
        let mut games = HashMap::new();
        for link in links {
            if let Some(game) = link.game {
                games.entry(link.uid).or_insert(game);
            }
        }
        Ok(games)
    }

    /// The only game on a PC with exactly this title.
    async fn titled(&self, title: &str) -> Result<Option<Game>, Failure> {
        let words = titles::to_search(title).replace(['"', '\\'], " ");
        let query = format!(
            "search \"{words}\"; fields {}; where platforms = {PLATFORMS}; limit 50;",
            FIELDS.join(",")
        );
        let games: Vec<Game> = self.ask("games", query).await?;
        Ok(super::only(games, |game| {
            titles::same_title(&game.name, title)
        }))
    }
}

impl Facts {
    pub(super) async fn ask_igdb(&self, library: &Mutex<Library>) -> Result<(), Failure> {
        let games = unknown(library, Origin::Igdb).await?;
        let Some(key) = self.keys.key(KeyName::Igdb)? else {
            return Ok(());
        };
        if games.is_empty() {
            return Ok(());
        }
        let request = sign_in(&self.client, &self.sites.igdb_token, &key);
        let request = request.ok_or("the key is not an ID and a secret")?;
        let (_, token) = read(request, LARGEST).await?;
        let token: Token = serde_json::from_slice(&token)?;
        let pass = Pass {
            facts: self,
            id: key.split(':').next().unwrap_or_default().to_owned(),
            token: token.access_token,
        };
        for part in games.chunks(AT_ONCE) {
            let of = |store: Provider| {
                let games = part.iter().filter(move |game| game.provider == store);
                let numbers = games.map(|game| game.external_id.as_str());
                numbers.filter(|id| is_number(id)).collect::<Vec<_>>()
            };
            // Its own numbers for the two stores.
            let steam = pass.numbered(1, &of(Provider::Steam)).await?;
            let gog = pass.numbered(5, &of(Provider::Gog)).await?;
            let find = |game: &Unknown| match game.provider {
                Provider::Steam => steam.get(&game.external_id).cloned(),
                Provider::Gog => gog.get(&game.external_id).cloned(),
                _ => None,
            };
            let (known, others): (Vec<_>, Vec<_>) =
                part.iter().partition(|game| find(game).is_some());
            let known = known.into_iter().map(|game| Asked {
                source: game.source.clone(),
                about: find(game).and_then(|found| filled(about(found))),
            });
            keep(library, Origin::Igdb, known.collect()).await?;
            for game in others {
                let found = pass.titled(&game.title).await?;
                let answer = Asked {
                    source: game.source.clone(),
                    about: found.and_then(|found| filled(about(found))),
                };
                keep(library, Origin::Igdb, vec![answer]).await?;
            }
        }
        Ok(())
    }
}

fn about(game: Game) -> About {
    let companies = |wanted: fn(&Company) -> bool| {
        let fits = game.involved_companies.iter().filter(|one| wanted(one));
        fits.map(|one| one.company.name.clone()).collect()
    };
    let has = |name: &str| game.game_modes.iter().any(|mode| mode.name == name);
    let modes = [
        ("Single player", "Single-player"),
        ("Multiplayer", "Multi-player"),
        ("Co-operative", "Co-op"),
    ];
    let count = game.aggregated_rating_count;
    About {
        description: description(&game.summary),
        year: game.first_release_date.map(year_of),
        developers: companies(|one| one.developer),
        publishers: companies(|one| one.publisher),
        modes: modes
            .into_iter()
            .filter(|(name, _)| has(name))
            .map(|(_, mode)| mode.to_owned())
            .collect(),
        ratings: percent(game.aggregated_rating, count)
            .map(|percent| Rating {
                origin: Origin::Igdb,
                percent,
                count,
            })
            .into_iter()
            .collect(),
        genres: game
            .genres
            .into_iter()
            .map(|genre| genre.name)
            .take(GENRES)
            .collect(),
        ..About::default()
    }
}
