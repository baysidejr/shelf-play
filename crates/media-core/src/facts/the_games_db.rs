//! TheGamesDB, a collection that volunteers fill. It knows games by their titles only, and gives each key a
//! number of requests for a month. See <https://api.thegamesdb.net/>.

use std::collections::HashMap;

use contracts::KeyName;
use domain::{About, Origin};
use library::{Asked, Library};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

use super::{Facts, GENRES, PAUSE, description, filled, keep, unknown, year};
use crate::Failure;
use crate::stores::{read, titles};

/// Its lists of companies are long.
const LARGEST: usize = 32 * 1024 * 1024;
/// Its number for PCs.
const PC: &str = "1";

#[derive(Debug, Deserialize)]
struct Answer<T> {
    data: T,
}

#[derive(Debug, Deserialize)]
struct Games {
    #[serde(default)]
    games: Vec<Game>,
}

#[derive(Debug, Deserialize)]
struct Game {
    game_title: String,
    release_date: Option<String>,
    overview: Option<String>,
    /// The most that can play.
    players: Option<u32>,
    /// Such as `T - Teen`.
    rating: Option<String>,
    developers: Option<Vec<u32>>,
    publishers: Option<Vec<u32>>,
    genres: Option<Vec<u32>>,
}

#[derive(Debug, Deserialize)]
struct Named {
    name: String,
}

type Names = HashMap<u32, Named>;

#[derive(Debug, Deserialize)]
struct Genres {
    genres: Names,
}

#[derive(Debug, Deserialize)]
struct Developers {
    developers: Names,
}

#[derive(Debug, Deserialize)]
struct Publishers {
    publishers: Names,
}

struct Lists {
    genres: Names,
    developers: Names,
    publishers: Names,
}

impl Facts {
    pub(super) async fn ask_the_games_db(&self, library: &Mutex<Library>) -> Result<(), Failure> {
        let games = unknown(library, Origin::TheGamesDb).await?;
        let Some(key) = self.keys.key(KeyName::TheGamesDb)? else {
            return Ok(());
        };
        // Its answers only have the numbers of names. Every request counts, so the lists wait for a use.
        let mut lists = None;
        for game in games {
            let query = [
                ("name", titles::to_search(&game.title)),
                ("filter[platform]", PC.into()),
                ("fields", "players,publishers,genres,overview,rating".into()),
            ];
            let found: Games = self.ask_them(&key, "Games/ByGameName", &query).await?;
            let same = |found: &Game| titles::same_title(&found.game_title, &game.title);
            let about = match super::only(found.games, same) {
                None => None,
                Some(found) => {
                    if lists.is_none() {
                        let genres: Genres = self.ask_them(&key, "Genres", &[]).await?;
                        let developers: Developers = self.ask_them(&key, "Developers", &[]).await?;
                        let publishers: Publishers = self.ask_them(&key, "Publishers", &[]).await?;
                        lists = Some(Lists {
                            genres: genres.genres,
                            developers: developers.developers,
                            publishers: publishers.publishers,
                        });
                    }
                    lists.as_ref().and_then(|lists| filled(about(found, lists)))
                }
            };
            let source = game.source;
            keep(library, Origin::TheGamesDb, vec![Asked { source, about }]).await?;
        }
        Ok(())
    }

    async fn ask_them<T: DeserializeOwned>(
        &self,
        key: &str,
        what: &str,
        query: &[(&str, String)],
    ) -> Result<T, Failure> {
        tokio::time::sleep(PAUSE).await;
        let address = format!("{}/{what}", self.sites.the_games_db);
        let request = self.client.get(address).query(&[("apikey", key)]);
        let (_, answer) = read(request.query(query), LARGEST).await?;
        Ok(serde_json::from_slice::<Answer<T>>(&answer)?.data)
    }
}

fn about(game: Game, lists: &Lists) -> About {
    let names = |ids: Option<Vec<u32>>, list: &Names| {
        let ids = ids.unwrap_or_default().into_iter();
        ids.filter_map(|id| Some(list.get(&id)?.name.clone()))
            .collect::<Vec<_>>()
    };
    let mut genres = names(game.genres, &lists.genres);
    genres.truncate(GENRES);
    let modes = match game.players {
        None | Some(0) => Vec::new(),
        Some(1) => vec!["Single-player".to_owned()],
        Some(_) => vec!["Multi-player".to_owned()],
    };
    let age = game.rating.as_deref();
    let age = age.and_then(|age| Some(age.split_once(" - ")?.1.trim()));
    About {
        description: game.overview.as_deref().and_then(description),
        year: game.release_date.as_deref().and_then(year),
        developers: names(game.developers, &lists.developers),
        publishers: names(game.publishers, &lists.publishers),
        genres,
        modes,
        age: age.map(|age| format!("ESRB {age}")),
        ..About::default()
    }
}
