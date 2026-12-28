//! Covers of films from The Movie Database, for films without one on this computer. It asks only once the
//! owner put a key of their own in `tmdb.txt`, and it sends nothing but the title and year of a film.
//! See <https://developer.themoviedb.org/reference/search-movie>.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex as Quick;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use contracts::Status;
use domain::{Pictures, Provider};
use library::{Library, Shown};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::Failure;
use crate::log::Log;

/// Windows hides the end of a name, so a new text file can get a second one.
const KEYS: [&str; 2] = ["tmdb.txt", "tmdb.txt.txt"];
const ASKED: &str = "tmdb.json";
const DAY: u64 = 24 * 60 * 60;
/// They may be kept for six months at most.
const FOUND_AGAIN: u64 = 150 * DAY;
const MISSING_AGAIN: u64 = 30 * DAY;
/// Far below the 40 requests per second that they allow.
const PAUSE: Duration = Duration::from_millis(250);
const ANSWER: Duration = Duration::from_secs(20);
const LARGEST: usize = 16 * 1024 * 1024;

/// Where The Movie Database answers. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct FilmSite {
    pub api: String,
    pub pictures: String,
}

impl Default for FilmSite {
    fn default() -> Self {
        Self {
            api: "https://api.themoviedb.org/3".into(),
            pictures: "https://image.tmdb.org/t/p".into(),
        }
    }
}

/// A film without a cover on this computer.
#[derive(Clone, Debug)]
pub struct Missing {
    pub external_id: String,
    pub title: String,
    pub has_backdrop: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    None,
    Good,
    Refused,
    Silent,
}

/// The answer about one film.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
struct Asked {
    /// In seconds since 1970.
    at: u64,
    found: bool,
}

pub struct Covers {
    data: PathBuf,
    site: FilmSite,
    last: Quick<Answer>,
}

impl Covers {
    pub fn new(data: &Path, site: FilmSite) -> Self {
        Self {
            data: data.into(),
            site,
            last: Quick::new(Answer::None),
        }
    }

    /// Whether films get their covers, and what to do otherwise.
    pub fn status(&self) -> (Status, &'static str) {
        match (key(&self.data), *self.last()) {
            (Ok(Some(_)), Answer::Refused) => (
                Status::NeedsSetup,
                "The Movie Database refuses the key in tmdb.txt.",
            ),
            (Ok(Some(_)), Answer::Silent) => (
                Status::Unavailable,
                "The Movie Database does not answer now.",
            ),
            (Ok(Some(_)), _) => (Status::Available, ""),
            _ => (
                Status::NeedsSetup,
                "Put your own key for The Movie Database in tmdb.txt.",
            ),
        }
    }

    fn last(&self) -> std::sync::MutexGuard<'_, Answer> {
        self.last.lock().expect("nothing panics with this lock")
    }

    /// Looks for the covers one after the other. The caller can stop waiting at any time, and the next call
    /// goes on from there.
    pub async fn look(&self, library: &Mutex<Library>, films: &[Missing], log: &Log) {
        let result = self.look_for_all(library, films).await;
        if let Err(error) = result {
            log.problem("The Movie Database", error.as_ref());
        }
    }

    async fn look_for_all(
        &self,
        library: &Mutex<Library>,
        films: &[Missing],
    ) -> Result<(), Failure> {
        let Some(key) = key(&self.data)? else {
            return Ok(());
        };
        let mut asked = self.asked()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let client = Client::builder().timeout(ANSWER).build()?;
        let site = Site {
            client,
            key,
            site: &self.site,
        };
        for film in films {
            let known = asked.get(&film.external_id);
            let rests = |known: &Asked| {
                if known.found {
                    FOUND_AGAIN
                } else {
                    MISSING_AGAIN
                }
            };
            if known.is_some_and(|known| now < known.at.saturating_add(rests(known))) {
                continue;
            }
            let found = self.film(&site, library, film).await;
            *self.last() = match &found {
                Ok(_) => Answer::Good,
                Err(error) if is_refused(error) => Answer::Refused,
                Err(_) => Answer::Silent,
            };
            // The next films would fare no better. The next look at the folders tries again.
            let found = found?;
            asked.insert(film.external_id.clone(), Asked { at: now, found });
            self.keep(&asked)?;
            tokio::time::sleep(PAUSE).await;
        }
        Ok(())
    }

    /// Says whether there is a cover for it.
    async fn film(
        &self,
        site: &Site<'_>,
        library: &Mutex<Library>,
        film: &Missing,
    ) -> Result<bool, Failure> {
        let mut found = None;
        for wanted in readings(&film.title) {
            found = one_match(&wanted, site.search(&wanted).await?);
            if found.is_some() {
                break;
            }
        }
        let Some(found) = found else {
            return Ok(false);
        };
        let Some(cover) = &found.poster_path else {
            return Ok(false);
        };
        let cover = self
            .fetch(site, "w500", cover, "tmdb-cover.download.jpg")
            .await?;
        let backdrop = match &found.backdrop_path {
            Some(path) if !film.has_backdrop => {
                let name = "tmdb-backdrop.download.jpg";
                Some(self.fetch(site, "w1280", path, name).await?)
            }
            _ => None,
        };
        let shown = Shown {
            provider: Provider::File,
            external_id: film.external_id.clone(),
            pictures: Pictures {
                cover: Some(cover.clone()),
                backdrop: backdrop.clone(),
            },
        };
        library.lock().await.show_pictures(&[shown]).await?;
        for file in [Some(cover), backdrop].into_iter().flatten() {
            fs::remove_file(file)?;
        }
        Ok(true)
    }

    async fn fetch(
        &self,
        site: &Site<'_>,
        size: &str,
        path: &str,
        name: &str,
    ) -> Result<PathBuf, Failure> {
        let picture = site.picture(size, path).await?;
        let file = self.data.join(name);
        fs::File::create(&file)?.write_all(&picture)?;
        Ok(file)
    }

    fn asked(&self) -> Result<BTreeMap<String, Asked>, Failure> {
        match fs::read(self.data.join(ASKED)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(BTreeMap::new()),
            // Nothing is lost when it is damaged, except for the time to ask again.
            text => Ok(serde_json::from_slice(&text?).unwrap_or_default()),
        }
    }

    fn keep(&self, asked: &BTreeMap<String, Asked>) -> Result<(), Failure> {
        let draft = self.data.join("tmdb.tmp");
        fs::write(&draft, serde_json::to_vec(asked)?)?;
        Ok(fs::rename(draft, self.data.join(ASKED))?)
    }
}

/// `None` without a file, or while it is empty.
fn key(data: &Path) -> std::io::Result<Option<String>> {
    for name in KEYS {
        match fs::read_to_string(data.join(name)) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            text => {
                let text = text?;
                // Some editors put a mark in front.
                let key = text.trim_start_matches('\u{feff}').trim();
                return Ok((!key.is_empty()).then(|| key.to_owned()));
            }
        }
    }
    Ok(None)
}

fn is_refused(error: &Failure) -> bool {
    let error = error.downcast_ref::<reqwest::Error>();
    error.and_then(reqwest::Error::status) == Some(StatusCode::UNAUTHORIZED)
}

struct Site<'a> {
    client: Client,
    key: String,
    site: &'a FilmSite,
}

#[derive(Debug, Deserialize)]
struct Page {
    results: Vec<Match>,
    total_pages: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Match {
    title: String,
    #[serde(default)]
    original_title: String,
    /// Such as `1999-03-31`, or empty.
    #[serde(default)]
    release_date: Option<String>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
}

impl Site<'_> {
    async fn search(&self, wanted: &Reading) -> Result<Page, Failure> {
        let mut request = self
            .client
            .get(format!("{}/search/movie", self.site.api))
            .query(&[("query", wanted.title.as_str())]);
        if let Some(year) = wanted.year {
            request = request.query(&[("year", year)]);
        }
        // They give everybody a short key and a long token.
        request = if self.key.contains('.') {
            request.bearer_auth(&self.key)
        } else {
            request.query(&[("api_key", &self.key)])
        };
        let page = checked(request.send().await)?.json().await;
        Ok(page.map_err(reqwest::Error::without_url)?)
    }

    async fn picture(&self, size: &str, path: &str) -> Result<Vec<u8>, Failure> {
        let address = format!("{}/{size}{path}", self.site.pictures);
        let mut answer = checked(self.client.get(address).send().await)?;
        let mut picture = Vec::new();
        while let Some(part) = answer.chunk().await.map_err(reqwest::Error::without_url)? {
            picture.extend_from_slice(&part);
            if picture.len() > LARGEST {
                return Err(Error::from(ErrorKind::FileTooLarge).into());
            }
        }
        Ok(picture)
    }
}

/// The address can hold the key and the title, so it stays out of every error.
fn checked(answer: reqwest::Result<Response>) -> Result<Response, reqwest::Error> {
    answer
        .and_then(Response::error_for_status)
        .map_err(reqwest::Error::without_url)
}

/// One way to read the name of a file or folder.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Reading {
    title: String,
    year: Option<u16>,
}

/// `Heat (1995)` has one reading. The number in `Harbor 1984` can be its year or a part of its title.
fn readings(name: &str) -> Vec<Reading> {
    let year_of = |text: &str| {
        let is_year = text.len() == 4 && text.bytes().all(|byte| byte.is_ascii_digit());
        let year = text.parse().ok().filter(|_| is_year)?;
        (1880..=2100).contains(&year).then_some(year)
    };
    let title = |text: &str| {
        text.trim_end_matches(|end: char| end.is_whitespace() || "-([".contains(end))
            .to_owned()
    };
    for (start, _) in name.match_indices(['(', '[']).rev() {
        let inside = name[start + 1..].split([')', ']']).next();
        if let Some(year) = inside.and_then(year_of)
            && !title(&name[..start]).is_empty()
        {
            return vec![Reading {
                title: title(&name[..start]),
                year: Some(year),
            }];
        }
    }
    let mut readings = Vec::new();
    // What comes after the year is about the file, such as its resolution.
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut start = 0;
    for word in name.split(' ') {
        words.push((start, word));
        start += word.len() + 1;
    }
    for (start, word) in words.into_iter().skip(1).rev() {
        if let Some(year) = year_of(word) {
            readings.push(Reading {
                title: title(&name[..start]),
                year: Some(year),
            });
            break;
        }
    }
    readings.push(Reading {
        title: name.trim().to_owned(),
        year: None,
    });
    readings
}

/// The film with exactly this title and year. When two fit, only the owner knows which one it is.
fn one_match(wanted: &Reading, page: Page) -> Option<Match> {
    let title = plain(&wanted.title);
    if title.is_empty() {
        return None;
    }
    let mut fits = page.results.into_iter().filter(|film| {
        let year = film.release_date.as_deref().and_then(|date| date.get(..4));
        (plain(&film.title) == title || plain(&film.original_title) == title)
            && wanted
                .year
                .is_none_or(|wanted| year.and_then(|year| year.parse().ok()) == Some(wanted))
    });
    let one = fits.next()?;
    // Without a year, another film of that name can be on the next page.
    let is_sure = wanted.year.is_some() || page.total_pages <= 1;
    (fits.next().is_none() && is_sure).then_some(one)
}

/// Without the signs that no file name can have, and without differences in writing.
fn plain(title: &str) -> String {
    title
        .replace('&', " and ")
        .chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::http::{HeaderMap, Uri, header};
    use axum::routing::get;
    use axum::{Json, Router};
    use local_games::{Clients, Contents};
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;
    use crate::{PictureFinder, Root, look_for_games};

    fn reading(title: &str, year: Option<u16>) -> Reading {
        Reading {
            title: title.into(),
            year,
        }
    }

    #[test]
    fn names_give_a_title_and_a_year() {
        let exact = [reading("Harbor Lights", Some(1999))];
        assert_eq!(readings("Harbor Lights (1999)"), exact);
        assert_eq!(readings("Harbor Lights (1999) [1080p]"), exact);
        assert_eq!(readings("Harbor Lights [1999]"), exact);
        let both = [
            reading("Harbor", Some(1984)),
            reading("Harbor 1984 1080p", None),
        ];
        assert_eq!(readings("Harbor 1984 1080p"), both);
        let number = "2001 A Harbor Odyssey";
        assert_eq!(readings(number), [reading(number, None)]);
        assert_eq!(readings("Übung"), [reading("Übung", None)]);
        assert_eq!(readings("(1999)"), [reading("(1999)", None)]);
    }

    #[test]
    fn only_one_exact_film_is_a_match() {
        let film = |title: &str, date: &str| Match {
            title: title.into(),
            release_date: Some(date.into()),
            ..Match::default()
        };
        let page = |results: &[Match], total_pages| Page {
            results: results.to_vec(),
            total_pages,
        };
        let two = [
            film("Harbor: Lights", "1999-03-31"),
            film("Harbor Lights", "2011-01-01"),
            film("Harbor Lights 2", "1999-01-01"),
        ];
        let find = |year, results: &[Match], pages| {
            let found = one_match(&reading("harbor lights", year), page(results, pages));
            found.map(|film| film.title)
        };
        assert_eq!(find(Some(1999), &two, 3), Some("Harbor: Lights".into()));
        assert_eq!(find(Some(2000), &two, 1), None);
        assert_eq!(find(None, &two, 1), None, "two have that name");
        assert_eq!(find(None, &two[..1], 1), Some("Harbor: Lights".into()));
        assert_eq!(find(None, &two[..1], 2), None, "there can be more");
        assert_eq!(plain("Salt & Pepper"), plain("salt and pepper!"));
    }

    #[test]
    fn both_kinds_of_file_name_hold_the_key() {
        let data = std::env::temp_dir().join(format!("shelf-play-key-{}", std::process::id()));
        fs::create_dir_all(&data).unwrap();
        assert_eq!(key(&data).unwrap(), None);
        fs::write(data.join("tmdb.txt.txt"), "\u{feff}abc\r\n").unwrap();
        assert_eq!(key(&data).unwrap(), Some("abc".into()));
        fs::write(data.join("tmdb.txt"), " \n").unwrap();
        assert_eq!(key(&data).unwrap(), None);
        fs::remove_dir_all(data).unwrap();
    }

    /// A stand-in for The Movie Database that knows one film. It notes what it is asked.
    async fn stand_in() -> (FilmSite, Arc<Quick<Vec<String>>>) {
        let heard = Arc::new(Quick::new(Vec::new()));
        let search = {
            let heard = heard.clone();
            async move |uri: Uri, headers: HeaderMap| {
                let token = headers.contains_key(header::AUTHORIZATION);
                let query = uri.query().unwrap().to_owned();
                if !token && !query.contains("api_key=right") {
                    return Err(StatusCode::UNAUTHORIZED);
                }
                let knows = query.contains("query=Harbor+Lights&year=1999");
                heard.lock().unwrap().push(query);
                let film = json!({"title": "Harbor Lights", "release_date": "1999-05-01",
                    "poster_path": "/cover.jpg", "backdrop_path": "/wide.jpg"});
                let results = if knows { vec![film] } else { Vec::new() };
                Ok(Json(json!({"results": results, "total_pages": 1})))
            }
        };
        // The start of a JPEG picture of 2 by 3 pixels.
        const PICTURE: [u8; 21] = [
            0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0, 3, 0, 2, 3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1,
        ];
        let router = Router::new()
            .route("/search/movie", get(search))
            .route("/w500/cover.jpg", get(async || PICTURE))
            .route("/w1280/wide.jpg", get(async || PICTURE));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await });
        let site = FilmSite {
            api: address.clone(),
            pictures: address,
        };
        (site, heard)
    }

    #[tokio::test]
    async fn a_film_gets_its_cover_once_the_owner_has_a_key() {
        let data = std::env::temp_dir().join(format!("shelf-play-covers-{}", std::process::id()));
        for film in ["Harbor Lights (1999)", "Home Video"] {
            fs::create_dir_all(data.join("films").join(film)).unwrap();
            fs::write(data.join("films").join(film).join("film.mkv"), "a film").unwrap();
        }
        let root = Root {
            name: "films".into(),
            path: data.join("films"),
            contents: Contents::Movies,
        };
        let library = Mutex::new(Library::open(&data).await.unwrap());
        let mut finder = PictureFinder::new(Clients::default());
        look_for_games(&library, root, &mut finder).await.unwrap();
        let films = finder.missing();
        assert_eq!(films.len(), 2);

        let (site, heard) = stand_in().await;
        let covers = Covers::new(&data, site);
        let log = Log::open(&data);
        let look = || covers.look(&library, &films, &log);
        look().await;
        assert_eq!(covers.status().0, Status::NeedsSetup);
        fs::write(data.join("tmdb.txt"), "wrong").unwrap();
        look().await;
        assert!(covers.status().1.contains("refuses"));
        assert!(heard.lock().unwrap().is_empty());

        fs::write(data.join("tmdb.txt"), "right\n").unwrap();
        look().await;
        assert_eq!(covers.status().0, Status::Available);
        let mut asked = heard.lock().unwrap().clone();
        asked.sort();
        let expected = [
            "query=Harbor+Lights&year=1999&api_key=right",
            "query=Home+Video&api_key=right",
        ];
        assert_eq!(asked, expected);
        let shown = "SELECT works.title, work_assets.role FROM work_assets
            JOIN works ON works.id = work_id ORDER BY role";
        let shown: Vec<(String, String)> = sqlx::query_as(shown)
            .fetch_all(library.lock().await.database())
            .await
            .unwrap();
        let film = |role: &str| ("Harbor Lights (1999)".to_owned(), role.to_owned());
        assert_eq!(shown, [film("backdrop"), film("cover")]);

        // Neither the one that was found nor the other is asked about again so soon.
        look().await;
        assert_eq!(heard.lock().unwrap().len(), 2);
        // The long token goes into a header, and it is no part of the address.
        fs::write(data.join("tmdb.txt"), "a.long.token").unwrap();
        fs::remove_file(data.join(ASKED)).unwrap();
        look().await;
        assert!(
            !heard
                .lock()
                .unwrap()
                .iter()
                .any(|asked| asked.contains("token"))
        );
        assert_eq!(heard.lock().unwrap().len(), 4);
        let written = fs::read_dir(data.join("log")).unwrap().flatten();
        for file in written {
            let text = fs::read_to_string(file.path()).unwrap();
            assert!(
                !text.contains("Harbor") && !text.contains("right"),
                "{text}"
            );
        }
        drop(library);
        let _ = fs::remove_dir_all(data);
    }
}
