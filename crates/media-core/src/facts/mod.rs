//! What a game is: its year, makers, genres, ratings and a description. GOG and Steam say it about the games
//! that came from them, and need no key. The owner can add one collection that also knows other games.
//! Nothing is sent but the number or the title of a game.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use contracts::Scraper;
use domain::{About, Origin, Provider};
use library::{Asked, Library, Unknown};
use reqwest::{Client, StatusCode, redirect::Policy};
use tokio::sync::Mutex;

use crate::Failure;
use crate::choices;
use crate::keys::Keys;
use crate::log::Log;
use crate::stores::Unread;

mod gog;
pub mod igdb;
mod steam;
mod the_games_db;

const ANSWER: Duration = Duration::from_secs(20);
/// Ratings change slowly.
const FRESH: i64 = 30 * 24 * 60 * 60 * 1_000;
/// IGDB allows four requests in a second, and nobody else says how many are fine.
const PAUSE: Duration = Duration::from_millis(300);
const LARGEST: usize = 4 * 1024 * 1024;
/// Longer descriptions are cut after a sentence.
const DESCRIPTION: usize = 600;
const GENRES: usize = 3;

/// Where facts come from. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct FactSites {
    pub gog_games: String,
    pub gog_catalog: String,
    pub steam_details: String,
    pub steam_tags: String,
    pub igdb_token: String,
    pub igdb: String,
    pub the_games_db: String,
}

impl Default for FactSites {
    fn default() -> Self {
        let steam = "https://api.steampowered.com";
        Self {
            gog_games: "https://api.gog.com/v2/games".into(),
            gog_catalog: "https://catalog.gog.com/v1/catalog".into(),
            steam_details: format!("{steam}/IStoreBrowseService/GetItems/v1/"),
            steam_tags: format!("{steam}/IStoreService/GetTagList/v1/"),
            igdb_token: "https://id.twitch.tv/oauth2/token".into(),
            igdb: "https://api.igdb.com/v4".into(),
            the_games_db: "https://api.thegamesdb.net/v1".into(),
        }
    }
}

pub struct Facts {
    data: PathBuf,
    client: Client,
    sites: FactSites,
    keys: Arc<Keys>,
}

impl Facts {
    pub fn new(data: &Path, sites: FactSites, keys: Arc<Keys>) -> reqwest::Result<Self> {
        let client = Client::builder().timeout(ANSWER).redirect(Policy::none());
        Ok(Self {
            data: data.into(),
            client: client.user_agent("media-center").build()?,
            sites,
            keys,
        })
    }

    /// Asks about the games that nobody has asked about lately. The caller can stop waiting at any time, and the
    /// next call goes on from there. One that does not answer never holds up the others.
    pub async fn look(&self, library: &Mutex<Library>, log: &Log) {
        let (stores, scraper) = match choices::facts(&self.data) {
            Ok(chosen) => chosen,
            Err(error) => return log.problem("choices.json", &error),
        };
        let gog = async {
            if stores && let Err(error) = self.ask_gog(library).await {
                log.problem("facts from GOG", error.as_ref());
            }
        };
        let steam = async {
            if stores && let Err(error) = self.ask_steam(library).await {
                log.problem("facts from Steam", error.as_ref());
            }
        };
        let scraper = async {
            let (name, result) = match scraper {
                Scraper::Off => return,
                Scraper::Igdb => ("IGDB", self.ask_igdb(library).await),
                Scraper::TheGamesDb => ("TheGamesDB", self.ask_the_games_db(library).await),
            };
            if let Err(error) = result {
                log.problem(name, error.as_ref());
            }
        };
        tokio::join!(gog, steam, scraper);
    }
}

async fn unknown(library: &Mutex<Library>, origin: Origin) -> Result<Vec<Unknown>, Failure> {
    let mut library = library.lock().await;
    Ok(library.without_facts(origin, FRESH).await?)
}

/// The games that came from one store. Tests and older versions have numbers that are none.
async fn numbered(
    library: &Mutex<Library>,
    origin: Origin,
    store: Provider,
) -> Result<Vec<Unknown>, Failure> {
    let mut games = unknown(library, origin).await?;
    games.retain(|game| game.provider == store && is_number(&game.external_id));
    Ok(games)
}

fn is_number(text: &str) -> bool {
    text.parse::<u32>().is_ok()
}

async fn keep(
    library: &Mutex<Library>,
    origin: Origin,
    answers: Vec<Asked>,
) -> Result<(), Failure> {
    let answers: Vec<Asked> = answers
        .into_iter()
        .map(|mut answer| {
            if let Some(about) = &mut answer.about {
                about.origins = vec![origin];
            }
            answer
        })
        .collect();
    Ok(library.lock().await.keep_facts(origin, &answers).await?)
}

/// A game that a site does not know is an answer too.
fn known<T>(answer: Result<T, Unread>) -> Result<Option<T>, Unread> {
    match answer {
        Err(Unread::Http(error)) if error.status() == Some(StatusCode::NOT_FOUND) => Ok(None),
        answer => answer.map(Some),
    }
}

/// When two games fit, only the owner knows which one it is.
fn only<T>(games: Vec<T>, fits: impl Fn(&T) -> bool) -> Option<T> {
    let mut games = games.into_iter().filter(fits);
    let one = games.next()?;
    games.next().is_none().then_some(one)
}

/// `None` for facts without a single fact.
fn filled(about: About) -> Option<About> {
    (about != About::default()).then_some(about)
}

/// The year in `1994-04-11T00:00:00+02:00`.
fn year(date: &str) -> Option<i32> {
    date.get(..4)?.parse().ok().filter(|year| *year > 1950)
}

/// `votes` of 0 say nothing.
fn percent(value: f64, votes: u32) -> Option<u8> {
    let is_one = votes > 0 && (0.0..=100.0).contains(&value);
    is_one.then(|| value.round() as u8)
}

/// The words of a page without its tags, cut after a whole sentence. A list or a heading after the first words
/// begins with what is on sale.
fn description(page: &str) -> Option<String> {
    let ends = page.match_indices('<').filter(|(place, _)| {
        let tag = &page[place + 1..];
        ["h1", "h2", "h3", "h4", "ul", "ol", "hr"]
            .iter()
            .any(|name| tag.starts_with(name))
    });
    let parts = ends.map(|(place, _)| &page[..place]).chain([page]);
    parts.map(words).find(|text| !text.is_empty()).map(cut)
}

fn words(page: &str) -> String {
    let mut text = String::new();
    let mut rest = page;
    while let Some(start) = rest.find('<') {
        text.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            rest = &rest[start..];
            break;
        };
        // Tags such as `<b>` can stand in the middle of a word.
        let tag = rest[start + 1..start + end].trim_start_matches('/');
        let name: String = tag
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if !["b", "i", "em", "strong", "u", "a", "span"].contains(&name.as_str()) {
            text.push(' ');
        }
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);
    for (code, sign) in [
        ("&nbsp;", " "),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&#039;", "'"),
        ("&apos;", "'"),
        ("&rsquo;", "’"),
        ("&lsquo;", "‘"),
        ("&ldquo;", "“"),
        ("&rdquo;", "”"),
        ("&ndash;", "–"),
        ("&mdash;", "—"),
        ("&hellip;", "…"),
        ("&reg;", "®"),
        ("&trade;", "™"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        // Last, or `&amp;lt;` would become a sign that nobody wrote.
        ("&amp;", "&"),
    ] {
        text = text.replace(code, sign);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: String) -> String {
    let Some((most, _)) = text.char_indices().nth(DESCRIPTION) else {
        return text;
    };
    let short = &text[..most];
    let sentence = short
        .char_indices()
        .rfind(|(place, sign)| ".!?".contains(*sign) && short[place + 1..].starts_with(' '));
    match sentence {
        Some((end, _)) => short[..=end].to_owned(),
        None => format!(
            "{}…",
            short.rsplit_once(' ').map_or(short, |(whole, _)| whole)
        ),
    }
}

#[cfg(test)]
mod tests;
