//! Timelines that people share, at <https://github.com/baysidejr/game-timelines>, so that nobody pays for
//! one twice. The service gets the list of all of them and looks for the owner's games in it by itself, so
//! GitHub only learns about a game when there is a timeline to get. It sends one only when the owner asks.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as Quick, MutexGuard};
use std::time::Duration;

use contracts::{CheckedCollection, CollectionState, CollectionView, KeyName, SharedTimelines};
use domain::{Chapter, Evidence, Id, Provider, Story};
use library::{Library, LibraryError, StoreGame};
use reqwest::{Client, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::github::{GitHub, NewFile};
use crate::keys::Keys;
use crate::log::Log;

/// Not the name of a draft, because an ID has no capital letters.
const TAKEN: &str = "SHARED.json";
/// Tells the service about new timelines. New games get theirs without asking again.
const LIST_IS_OLD: Duration = Duration::from_secs(6 * 60 * 60);
const ANSWER: Duration = Duration::from_secs(15);
const LARGEST_LIST: usize = 32 * 1024 * 1024;
const LARGEST: usize = 1_000_000;
const AT_ONCE: usize = 8;

/// Where the shared timelines are. Tests have a stand-in.
#[derive(Clone, Debug)]
pub struct SharedSite {
    /// The folder with `index.json`.
    pub files: String,
    pub api: String,
    pub repository: String,
}

impl Default for SharedSite {
    fn default() -> Self {
        Self {
            files: "https://raw.githubusercontent.com/baysidejr/game-timelines/main".into(),
            api: "https://api.github.com".into(),
            repository: "baysidejr/game-timelines".into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SharedError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("GitHub needs a key first. Enter it under Online services.")]
    NoKey,
    #[error("GitHub doesn't know your key. Enter it again under Online services.")]
    Refused,
    /// For somebody whose timeline needs a pull request.
    #[error(
        "Your GitHub key may not do this. It has to be a token (classic) with public_repo ticked."
    )]
    Forbidden,
    /// For somebody who may change the repository.
    #[error(
        "Your GitHub key may not change game-timelines. On GitHub, set its Contents to read and write."
    )]
    MayNotChange,
    #[error("The shared timelines can't be reached. Is this computer online?")]
    Silent,
    #[error("GitHub did not take it. Try again later.")]
    NotTaken,
    #[error("That shared timeline has a mistake in it.")]
    Unfit,
    #[error("Somebody has shared that already. Check for shared timelines in a few minutes.")]
    Known,
}

impl From<std::io::Error> for SharedError {
    fn from(error: std::io::Error) -> Self {
        LibraryError::Io(error).into()
    }
}

impl From<reqwest::Error> for SharedError {
    fn from(_: reqwest::Error) -> Self {
        Self::Silent
    }
}

/// `index.json`. Later versions may say more about each timeline.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct List {
    schema_version: u32,
    timelines: Vec<Entry>,
}

#[derive(Clone, Debug, Deserialize)]
struct Entry {
    file: String,
    title: String,
    #[serde(default)]
    gog: Vec<String>,
    #[serde(default)]
    steam: Vec<String>,
    sha256: String,
}

/// The game that a shared file is about.
#[derive(Debug, Serialize, Deserialize)]
struct About {
    title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gog: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steam: Vec<String>,
}

/// A shared file. It leaves out what only means something on the computer that it came from.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sheet {
    schema_version: u32,
    game: About,
    title: String,
    introduction: String,
    chapters: Vec<Value>,
}

/// Which shared file the history of a game is. A history with another revision is the owner's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Taken {
    file: String,
    sha256: String,
    revision: u32,
}

type AllTaken = BTreeMap<Id, Taken>;

#[derive(Debug, Default)]
struct Entries {
    all: Vec<Entry>,
    by_number: BTreeMap<(Provider, String), usize>,
    by_title: HashMap<String, Vec<usize>>,
    by_file: HashMap<String, usize>,
}

impl Entries {
    fn new(list: List) -> Self {
        let mut entries = Self {
            all: list.timelines,
            ..Self::default()
        };
        entries.all.retain(|entry| is_a_timeline(&entry.file));
        for (index, entry) in entries.all.iter().enumerate() {
            for (store, numbers) in [(Provider::Gog, &entry.gog), (Provider::Steam, &entry.steam)] {
                for number in numbers {
                    entries.by_number.insert((store, number.clone()), index);
                }
            }
            let title = domain::sort_title(&entry.title);
            entries.by_title.entry(title).or_default().push(index);
            entries.by_file.insert(entry.file.clone(), index);
        }
        entries
    }

    /// The timeline of exactly this game.
    fn of(&self, game: &StoreGame) -> Option<&Entry> {
        let mut found = game
            .numbers
            .iter()
            .filter_map(|number| self.by_number.get(number));
        found.next().map(|index| &self.all[*index])
    }

    /// One that only has the same title, such as from another store. It can be a remake, so the owner decides.
    fn like(&self, game: &StoreGame) -> Option<&Entry> {
        match self
            .by_title
            .get(&domain::sort_title(&game.title))?
            .as_slice()
        {
            [index] => Some(&self.all[*index]),
            _ => None,
        }
    }

    fn named(&self, file: &str) -> Option<&Entry> {
        self.by_file.get(file).map(|index| &self.all[*index])
    }
}

/// The name goes into an address.
fn is_a_timeline(file: &str) -> bool {
    let name = file.strip_prefix("timelines/");
    let name = name.and_then(|name| name.strip_suffix(".json"));
    let is_plain = |letter: u8| letter.is_ascii_alphanumeric() || letter == b'-';
    name.is_some_and(|name| !name.is_empty() && name.bytes().all(is_plain))
}

pub struct Shared {
    folder: PathBuf,
    site: SharedSite,
    keys: Arc<Keys>,
    library: Arc<Mutex<Library>>,
    log: Arc<Log>,
    now: Quick<(CollectionState, Arc<Entries>)>,
    /// One check or change at a time. Holds when the list came.
    turn: Mutex<Option<Instant>>,
}

impl Shared {
    pub fn new(
        folder: PathBuf,
        site: SharedSite,
        keys: Arc<Keys>,
        library: Arc<Mutex<Library>>,
        log: Arc<Log>,
    ) -> Self {
        Self {
            folder,
            site,
            keys,
            library,
            log,
            now: Quick::new((CollectionState::Waiting, Arc::default())),
            turn: Mutex::new(None),
        }
    }

    pub async fn view(&self) -> Result<CollectionView, SharedError> {
        let (state, entries) = self.now().clone();
        let games = self.library.lock().await.store_games().await?;
        let taken = self.taken()?;
        let mut view = CollectionView {
            state,
            in_use: 0,
            offered: Vec::new(),
            own: Vec::new(),
        };
        for game in games {
            if is_taken(&game, &taken) {
                view.in_use += 1;
                continue;
            }
            let exact = entries.of(&game).is_some();
            if game.history.is_some() && !exact {
                view.own.push(game.work.clone());
            }
            // Without a history, the next check gets the exact one by itself.
            if (exact && game.history.is_some()) || (!exact && entries.like(&game).is_some()) {
                view.offered.push(game.work);
            }
        }
        Ok(view)
    }

    /// The games whose shared timeline comes by itself, or waits for the owner. Nobody has to pay for these.
    pub async fn without_cost(&self) -> Result<HashSet<Id>, LibraryError> {
        let entries = self.now().1.clone();
        let games = self.library.lock().await.store_games().await?;
        let has_one = |game: &StoreGame| entries.of(game).is_some() || entries.like(game).is_some();
        let found = games.into_iter().filter(has_one);
        Ok(found.map(|game| game.work).collect())
    }

    /// Gets the timelines for games without one, and newer versions of the ones that came from here. What the
    /// owner made or chose stays. `is_busy` says for which games there is a draft or a turn.
    pub async fn check(
        &self,
        is_new_list: bool,
        is_busy: impl Fn(&Id) -> bool,
    ) -> Result<CheckedCollection, SharedError> {
        let mut turn = self.turn.lock().await;
        let client = client()?;
        let is_old = turn.is_none_or(|came| came.elapsed() >= LIST_IS_OLD);
        if is_old || is_new_list {
            self.get_list(&client).await?;
            *turn = Some(Instant::now());
        }
        let entries = self.now().1.clone();
        let games = self.library.lock().await.store_games().await?;
        let mut taken = self.taken()?;
        let mut wanted = Vec::new();
        for game in games {
            let entry = if game.history.is_none() {
                entries.of(&game).filter(|_| !is_busy(&game.work))
            } else if is_taken(&game, &taken) {
                let before = &taken[&game.work];
                let entry = entries.named(&before.file).or_else(|| entries.of(&game));
                entry.filter(|entry| entry.sha256 != before.sha256)
            } else {
                None
            };
            if let Some(entry) = entry {
                wanted.push((game, entry.clone()));
            }
        }
        let mut checked = CheckedCollection::default();
        for some in wanted.chunks(AT_ONCE) {
            let mut coming = JoinSet::new();
            for (game, entry) in some.iter().cloned() {
                let (client, files) = (client.clone(), self.site.files.clone());
                coming.spawn(async move {
                    let sheet = get_sheet(&client, &files, &entry).await;
                    (game, entry, sheet)
                });
            }
            while let Some(one) = coming.join_next().await {
                let (game, entry, sheet) = one.map_err(|_| SharedError::Silent)?;
                let result = match sheet {
                    Ok(sheet) => self.put_up(&game, &entry, sheet, &mut taken).await,
                    Err(error) => Err(error),
                };
                match result {
                    Ok(()) if game.history.is_some() => checked.updated += 1,
                    Ok(()) => checked.added += 1,
                    // One bad file, or a history that came in between, does not keep the others away.
                    Err(
                        error @ (SharedError::Unfit
                        | SharedError::Library(LibraryError::Changed(_))),
                    ) => self.log.problem("a shared timeline", &error),
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(checked)
    }

    /// Makes the shared timeline the history of a game. `expected` is the revision that the owner agreed to
    /// replace.
    pub async fn take(&self, work: &Id, expected: Option<u32>) -> Result<(), SharedError> {
        let _turn = self.turn.lock().await;
        let entries = self.now().1.clone();
        let game = self.game(work).await?;
        if game.history.as_ref().map(|(_, revision)| *revision) != expected {
            let active = game.history.map(|(_, revision)| revision);
            return Err(LibraryError::Changed(active).into());
        }
        let entry = entries.of(&game).or_else(|| entries.like(&game));
        let entry = entry.ok_or(LibraryError::NotFound)?;
        let sheet = get_sheet(&client()?, &self.site.files, entry).await?;
        let mut taken = self.taken()?;
        self.put_up(&game, entry, sheet, &mut taken).await
    }

    /// Shares the owner's own history of one game, or all that nobody has shared yet.
    pub async fn share(&self, work: Option<&Id>) -> Result<SharedTimelines, SharedError> {
        let key = self.keys.key(KeyName::Github)?.ok_or(SharedError::NoKey)?;
        let mut turn = self.turn.lock().await;
        let client = client()?;
        // Somebody can have shared one since.
        self.get_list(&client).await?;
        *turn = Some(Instant::now());
        let entries = self.now().1.clone();
        let mut taken = self.taken()?;
        let games = match work {
            Some(work) => vec![self.game(work).await?],
            None => self.library.lock().await.store_games().await?,
        };
        let mut files = Vec::new();
        let mut shared = Vec::new();
        for game in games {
            let Some((history, revision)) = &game.history else {
                continue;
            };
            if is_taken(&game, &taken) || entries.of(&game).is_some() {
                continue;
            }
            let story = self.library.lock().await.story(history, *revision).await?;
            let Some(file) = file_of(&game, &story)? else {
                continue;
            };
            let kept = Taken {
                file: file.path.clone(),
                sha256: digest(file.text.as_bytes()),
                revision: *revision,
            };
            files.push(file);
            shared.push((game.work, kept));
        }
        if files.is_empty() {
            return Err(SharedError::Known);
        }
        let hub = GitHub::new(client, &self.site.api, &self.site.repository, &key);
        let done = hub.add(files).await?;
        shared.retain(|(_, kept)| done.paths.contains(&kept.file));
        let count = shared.len();
        taken.extend(shared);
        self.keep(&taken)?;
        Ok(SharedTimelines {
            count,
            address: done.address,
            waits: done.waits,
        })
    }

    async fn game(&self, work: &Id) -> Result<StoreGame, SharedError> {
        let games = self.library.lock().await.store_games().await?;
        let game = games.into_iter().find(|game| game.work == *work);
        Ok(game.ok_or(LibraryError::NotFound)?)
    }

    async fn get_list(&self, client: &Client) -> Result<(), SharedError> {
        let result = async {
            let address = format!("{}/index.json", self.site.files);
            let text = get(client, &address, LARGEST_LIST).await?;
            let list: List = serde_json::from_slice(&text).map_err(|_| SharedError::Unfit)?;
            if list.schema_version == 1 {
                Ok(Entries::new(list))
            } else {
                Err(SharedError::Unfit)
            }
        };
        let result = result.await;
        let mut now = self.now();
        match result {
            Ok(entries) => {
                *now = (CollectionState::Works, Arc::new(entries));
                Ok(())
            }
            // The list from before is still good for something.
            Err(error) => {
                now.0 = CollectionState::Silent;
                Err(error)
            }
        }
    }

    async fn put_up(
        &self,
        game: &StoreGame,
        entry: &Entry,
        sheet: Sheet,
        taken: &mut AllTaken,
    ) -> Result<(), SharedError> {
        let story = story_of(game, sheet)?;
        let before = game.history.as_ref().map(|(_, revision)| *revision);
        let mut library = self.library.lock().await;
        let revision = match library.publish_story(&story, before).await {
            Err(LibraryError::Invalid(_)) => return Err(SharedError::Unfit),
            revision => revision?,
        };
        drop(library);
        let kept = Taken {
            file: entry.file.clone(),
            sha256: entry.sha256.clone(),
            revision,
        };
        taken.insert(game.work.clone(), kept);
        self.keep(taken)
    }

    fn taken(&self) -> Result<AllTaken, SharedError> {
        match fs::read(self.folder.join(TAKEN)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(AllTaken::new()),
            // Without it, all histories count as the owner's own, and none is replaced.
            text => Ok(serde_json::from_slice(&text?).unwrap_or_default()),
        }
    }

    fn keep(&self, taken: &AllTaken) -> Result<(), SharedError> {
        let text = serde_json::to_vec_pretty(taken).map_err(LibraryError::Json)?;
        Ok(replace(&self.folder.join(TAKEN), &text)?)
    }

    fn now(&self) -> MutexGuard<'_, (CollectionState, Arc<Entries>)> {
        self.now.lock().expect("nothing panics with this lock")
    }
}

fn is_taken(game: &StoreGame, taken: &AllTaken) -> bool {
    let revision = game.history.as_ref().map(|(_, revision)| *revision);
    taken.get(&game.work).map(|taken| taken.revision) == revision && revision.is_some()
}

/// GitHub refuses programs that don't say what they are.
fn client() -> Result<Client, SharedError> {
    let client = Client::builder().timeout(ANSWER).user_agent("media-center");
    Ok(client.build()?)
}

async fn get(client: &Client, address: &str, most: usize) -> Result<Vec<u8>, SharedError> {
    let answer = client.get(address).send().await;
    let mut answer = answer.and_then(Response::error_for_status)?;
    let mut text = Vec::new();
    while let Some(part) = answer.chunk().await? {
        text.extend_from_slice(&part);
        if text.len() > most {
            return Err(SharedError::Unfit);
        }
    }
    Ok(text)
}

async fn get_sheet(client: &Client, files: &str, entry: &Entry) -> Result<Sheet, SharedError> {
    let address = format!("{files}/{}", entry.file);
    let text = get(client, &address, LARGEST).await?;
    // For a few minutes after a change, the list and the file can be from different days.
    if digest(&text) != entry.sha256 {
        return Err(SharedError::Unfit);
    }
    serde_json::from_slice(&text).map_err(|_| SharedError::Unfit)
}

fn digest(text: &[u8]) -> String {
    packaging::digest(text).expect("memory can always be read")
}

/// Gives a shared timeline the IDs of this library. Publishing checks the rest.
fn story_of(game: &StoreGame, sheet: Sheet) -> Result<Story, SharedError> {
    if sheet.schema_version != 1 {
        return Err(SharedError::Unfit);
    }
    let mut chapters = Vec::new();
    for mut chapter in sheet.chapters {
        let events = chapter["events"].as_array_mut();
        for event in events.ok_or(SharedError::Unfit)? {
            let event = event.as_object_mut().ok_or(SharedError::Unfit)?;
            event.insert("artifacts".into(), json!([]));
        }
        let chapter: Chapter = serde_json::from_value(chapter).map_err(|_| SharedError::Unfit)?;
        // These would mean something else here.
        let is_foreign = chapter.events.iter().any(|event| {
            let is_file = |source: &Evidence| matches!(source, Evidence::Asset { .. });
            event.play_work_id.is_some()
                || event.edition_id.is_some()
                || event.sources.iter().any(is_file)
        });
        if is_foreign {
            return Err(SharedError::Unfit);
        }
        chapters.push(chapter);
    }
    let id = match &game.history {
        Some((id, _)) => id.clone(),
        None => {
            let name: String = format!("t-{}", game.work).chars().take(64).collect();
            Id::try_from(name).map_err(|_| SharedError::Unfit)?
        }
    };
    Ok(Story {
        schema_version: 1,
        id,
        work_id: game.work.clone(),
        title: sheet.title,
        introduction: sheet.introduction,
        chapters,
    })
}

/// The file to share. `None` when nothing in the history has a source that others can open.
fn file_of(game: &StoreGame, story: &Story) -> Result<Option<NewFile>, SharedError> {
    let mut chapters = Vec::new();
    for chapter in &story.chapters {
        let mut events = Vec::new();
        for event in &chapter.events {
            let mut event = event.clone();
            event
                .sources
                .retain(|source| matches!(source, Evidence::Link { .. }));
            if event.sources.is_empty() {
                continue;
            }
            event.play_work_id = None;
            event.edition_id = None;
            let mut event = serde_json::to_value(event).map_err(LibraryError::Json)?;
            if let Some(event) = event.as_object_mut() {
                event.remove("artifacts");
            }
            events.push(event);
        }
        if !events.is_empty() {
            chapters.push(json!({"id": chapter.id, "title": chapter.title, "events": events}));
        }
    }
    let numbers = |store: Provider| -> Vec<String> {
        let is_number = |text: &String| {
            (1..=20).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
        };
        let of_store = game.numbers.iter().filter(|(of, _)| *of == store);
        let numbers = of_store.map(|(_, number)| number.clone());
        numbers.filter(is_number).take(20).collect()
    };
    let (gog, steam) = (numbers(Provider::Gog), numbers(Provider::Steam));
    let first = gog.first().map(|number| ("gog", number));
    let first = first.or_else(|| steam.first().map(|number| ("steam", number)));
    let Some((store, number)) = first.filter(|_| !chapters.is_empty()) else {
        return Ok(None);
    };
    let path = format!("timelines/{}-{store}-{number}.json", plain(&game.title));
    let sheet = Sheet {
        schema_version: 1,
        game: About {
            title: game.title.chars().take(200).collect(),
            gog,
            steam,
        },
        title: story.title.clone(),
        introduction: story.introduction.clone(),
        chapters,
    };
    let text = serde_json::to_string_pretty(&sheet).map_err(LibraryError::Json)?;
    Ok(Some(NewFile {
        path,
        title: game.title.clone(),
        text: text + "\n",
    }))
}

fn plain(title: &str) -> String {
    let lower = title.to_lowercase();
    let words = lower.split(|letter: char| !letter.is_ascii_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    let mut name = words.join("-");
    name.truncate(60);
    match name.trim_matches('-') {
        "" => "game".into(),
        name => name.into(),
    }
}

/// In one step, so that a file is never half written.
pub fn replace(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let draft = file.with_extension("tmp");
    fs::write(&draft, text)?;
    fs::rename(draft, file)
}

impl SharedError {
    pub fn of_status(status: StatusCode) -> Self {
        match status {
            StatusCode::UNAUTHORIZED => Self::Refused,
            // For a key that may not see something, GitHub says that it is not there.
            StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => Self::Forbidden,
            _ => Self::NotTaken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(title: &str, numbers: &[(Provider, &str)]) -> StoreGame {
        StoreGame {
            work: Id::try_from("w1".to_owned()).unwrap(),
            title: title.into(),
            history: None,
            numbers: numbers
                .iter()
                .map(|(store, number)| (*store, (*number).into()))
                .collect(),
        }
    }

    #[test]
    fn a_shared_history_comes_back_the_same() {
        let text = include_str!("../../../stories/steel-story.json");
        let story: Story = serde_json::from_str(text).unwrap();
        let game = game(
            "Beneath a Steel Sky!",
            &[(Provider::Gog, "1207658695"), (Provider::Steam, "1368340")],
        );
        let file = file_of(&game, &story).unwrap().unwrap();
        assert_eq!(
            file.path,
            "timelines/beneath-a-steel-sky-gog-1207658695.json"
        );
        assert!(is_a_timeline(&file.path));
        for word in ["steel-story", "\"steel-sky\"", "artifacts", "playWorkId"] {
            assert!(!file.text.contains(word), "{word}");
        }
        let back = story_of(&game, serde_json::from_str(&file.text).unwrap()).unwrap();
        assert_eq!(back.work_id, game.work);
        assert_eq!(back.events().count(), story.events().count());
        let document = serde_json::to_value(&back).unwrap();
        assert_eq!(history_model::problems(&document), []);
    }

    #[test]
    fn a_number_tells_games_with_one_title_apart() {
        let list = json!({"schemaVersion": 1, "timelines": [
            {"file": "timelines/a.json", "title": "Doom", "gog": ["1"], "steam": [], "sha256": ""},
            {"file": "timelines/b.json", "title": "Doom", "steam": ["2"], "sha256": ""},
            {"file": "timelines/c.json", "title": "Orbit", "steam": ["3"], "sha256": ""},
            {"file": "../secret.json", "title": "Tide", "steam": ["4"], "sha256": "", "events": 3}]});
        let entries = Entries::new(serde_json::from_value(list).unwrap());
        let file = |entry: Option<&Entry>| entry.map(|entry| entry.file.clone());
        let doom = game("Doom", &[(Provider::Steam, "2")]);
        assert_eq!(file(entries.of(&doom)).unwrap(), "timelines/b.json");
        assert_eq!(file(entries.like(&doom)), None, "two have that title");
        let orbit = game("Orbit", &[(Provider::Gog, "3")]);
        assert_eq!(file(entries.of(&orbit)), None, "that is another store");
        assert_eq!(file(entries.like(&orbit)).unwrap(), "timelines/c.json");
        assert!(
            entries
                .of(&game("Tide", &[(Provider::Steam, "4")]))
                .is_none()
        );
    }
}
