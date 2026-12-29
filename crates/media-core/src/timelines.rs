//! Histories that Claude writes for the owner, one after another. Each one costs the owner money, so nothing
//! starts by itself, and a draft that was paid for waits in a file until the owner keeps it or throws it away.

use std::collections::VecDeque;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as Lock, MutexGuard};
use std::time::Duration;

use contracts::{
    CheckedCollection, DraftView, HistoryView, KeyName, SharedTimelines, TimelineState,
    TimelineView, TimelinesView,
};
use domain::{Id, Provider, Story, WorkKind};
use library::{Filter, Library, LibraryError, PAGE_LIMIT};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, Notify};

use crate::claude::{Game, NotWritten, Written, write};
use crate::keys::Keys;
use crate::log::Log;
use crate::shared::{Shared, SharedError, replace};

const CUT_OFF: &str = "The computer stopped before it was done. Try again.";
/// Not the name of a draft, because an ID has no capital letters.
const SPENT: &str = "SPENT.json";

#[derive(Debug, thiserror::Error)]
pub enum TimelineError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Shared(#[from] SharedError),
    #[error("Claude needs a key first. Enter it under Online services.")]
    NoKey,
    #[error("Claude writes about this game already.")]
    Busy,
}

impl From<std::io::Error> for TimelineError {
    fn from(error: std::io::Error) -> Self {
        LibraryError::Io(error).into()
    }
}

/// What is in the file of a game.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "state")]
enum Kept {
    Writing {
        title: String,
    },
    Draft {
        title: String,
        story: Box<Story>,
        left_out: usize,
    },
    Failed {
        title: String,
        reason: String,
    },
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
struct Spent {
    answers: u32,
    cents: f64,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<(Id, String)>,
    writing: Option<(Id, String)>,
    spent: Spent,
}

pub struct Timelines {
    folder: PathBuf,
    site: String,
    keys: Arc<Keys>,
    library: Arc<Mutex<Library>>,
    state: Lock<State>,
    asked: Notify,
    stop: Notify,
    shared: Shared,
    looked: Notify,
    log: Arc<Log>,
}

impl Timelines {
    pub fn open(
        data: &Path,
        site: &str,
        shared: Shared,
        keys: Arc<Keys>,
        library: Arc<Mutex<Library>>,
        log: Arc<Log>,
    ) -> std::io::Result<Self> {
        let folder = data.join("timelines");
        fs::create_dir_all(&folder)?;
        let spent = match fs::read(folder.join(SPENT)) {
            Ok(text) => serde_json::from_slice(&text).unwrap_or_default(),
            Err(_) => Spent::default(),
        };
        let timelines = Self {
            folder,
            site: site.into(),
            keys,
            library,
            state: Lock::new(State {
                spent,
                ..State::default()
            }),
            asked: Notify::new(),
            stop: Notify::new(),
            shared,
            looked: Notify::new(),
            log,
        };
        for (work, kept) in timelines.kept()? {
            if let Kept::Writing { title } = kept {
                let reason = CUT_OFF.into();
                timelines.keep_file(&work, &Kept::Failed { title, reason })?;
            }
        }
        Ok(timelines)
    }

    pub async fn view(&self) -> Result<TimelinesView, TimelineError> {
        let collection = self.shared.view().await?;
        let ready = self.keys.key(KeyName::Anthropic)?.is_some();
        let without = self.without().await?.len();
        let kept = self.kept()?;
        let state = self.state();
        let line = |(work, title): &(Id, String), state| TimelineView {
            work_id: work.clone(),
            title: title.clone(),
            state,
            events: 0,
            reason: None,
        };
        let mut timelines = Vec::new();
        timelines.extend(
            state
                .writing
                .iter()
                .map(|one| line(one, TimelineState::Writing)),
        );
        timelines.extend(
            state
                .waiting
                .iter()
                .map(|one| line(one, TimelineState::Waiting)),
        );
        for (work, kept) in kept {
            let is_listed = timelines.iter().any(|other| other.work_id == work);
            let (title, state, events, reason) = match kept {
                _ if is_listed => continue,
                Kept::Writing { .. } => continue,
                Kept::Draft { title, story, .. } => {
                    (title, TimelineState::Draft, story.events().count(), None)
                }
                Kept::Failed { title, reason } => (title, TimelineState::Failed, 0, Some(reason)),
            };
            timelines.push(TimelineView {
                work_id: work,
                title,
                state,
                events,
                reason,
            });
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "nobody spends that much"
        )]
        let cents = state.spent.cents.ceil() as u32;
        Ok(TimelinesView {
            ready,
            timelines,
            without,
            answers: state.spent.answers,
            cents,
            collection,
        })
    }

    /// The shelves are up to date, so there can be games that a shared timeline is about.
    pub fn games_are_known(&self) {
        self.looked.notify_one();
    }

    /// Gets shared timelines after every look for games.
    pub async fn look_for_shared(&self) {
        loop {
            self.looked.notified().await;
            // Settings says so when nobody answers. The next look tries again.
            let _ = self.check(false).await;
        }
    }

    /// Gets shared timelines for the games that have none, and newer versions.
    pub async fn check(&self, is_new_list: bool) -> Result<CheckedCollection, TimelineError> {
        let is_busy = |work: &Id| self.state().has(work) || self.file(work).exists();
        let checked = self.shared.check(is_new_list, is_busy).await?;
        if checked != CheckedCollection::default() {
            self.changed().await;
        }
        Ok(checked)
    }

    pub async fn take(&self, work: &Id, expected: Option<u32>) -> Result<(), TimelineError> {
        self.shared.take(work, expected).await?;
        self.changed().await;
        Ok(())
    }

    pub async fn share(&self, work: Option<&Id>) -> Result<SharedTimelines, TimelineError> {
        let shared = self.shared.share(work).await?;
        self.changed().await;
        Ok(shared)
    }

    /// Asks for one game, or for all that have no history. Returns how many that are.
    pub async fn ask(&self, work: Option<&Id>, profile: &Id) -> Result<usize, TimelineError> {
        if self.keys.key(KeyName::Anthropic)?.is_none() {
            return Err(TimelineError::NoKey);
        }
        let wanted = match work {
            None => self.without().await?,
            Some(work) => {
                let mut library = self.library.lock().await;
                let found = library.work(work, profile).await?;
                match found {
                    Some((card, _)) if card.kind == WorkKind::Game => vec![(card.id, card.title)],
                    _ => return Err(LibraryError::NotFound.into()),
                }
            }
        };
        let mut added = 0;
        {
            let mut state = self.state();
            for (work, title) in wanted {
                if !state.has(&work) {
                    state.waiting.push_back((work, title));
                    added += 1;
                }
            }
        }
        if added == 0 && work.is_some() {
            return Err(TimelineError::Busy);
        }
        self.asked.notify_one();
        self.changed().await;
        Ok(added)
    }

    /// Forgets the games that wait, and stops the one that is being written.
    pub async fn stop(&self) {
        let is_writing = {
            let mut state = self.state();
            state.waiting.clear();
            state.writing.is_some()
        };
        if is_writing {
            self.stop.notify_one();
        }
        self.changed().await;
    }

    pub async fn draft(&self, work: &Id, profile: &Id) -> Result<DraftView, TimelineError> {
        let (story, left_out) = self.story(work)?;
        let mut library = self.library.lock().await;
        let replaced = library.history_of(work, profile).await?;
        Ok(DraftView {
            view: HistoryView::new(&story),
            left_out,
            replaces: replaced.map(|reading| reading.revision),
        })
    }

    /// Makes a draft the history of its game. `expected` is the revision that the owner agreed to replace.
    pub async fn keep(
        &self,
        work: &Id,
        profile: &Id,
        expected: Option<u32>,
    ) -> Result<(), TimelineError> {
        let (mut story, _) = self.story(work)?;
        let mut library = self.library.lock().await;
        // A history can have come from a file since.
        if let Some(reading) = library.history_of(work, profile).await? {
            story.id = reading.history;
        }
        library.publish_story(&story, expected).await?;
        drop(library);
        self.forget(work).await
    }

    /// Throws a draft away, or the note about why there is none.
    pub async fn forget(&self, work: &Id) -> Result<(), TimelineError> {
        match fs::remove_file(self.file(work)) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(LibraryError::NotFound.into());
            }
            result => result?,
        }
        self.changed().await;
        Ok(())
    }

    /// Writes what was asked for, one game at a time.
    pub async fn work(&self) {
        loop {
            // Left over from a stop that came too late for the last one. No new one comes in between.
            let _ = tokio::time::timeout(Duration::ZERO, self.stop.notified()).await;
            let next = {
                let mut state = self.state();
                state.writing = state.waiting.pop_front();
                state.writing.clone()
            };
            let Some((work, title)) = next else {
                self.asked.notified().await;
                continue;
            };
            self.changed().await;
            let result = self.write_one(&work, title.clone()).await;
            let mut stop_all = false;
            let kept = match result {
                Ok(Some(Written { story, left_out })) => Some(Kept::Draft {
                    title,
                    story: Box::new(story),
                    left_out,
                }),
                Ok(None) => None,
                Err(NotWritten { reason, is_general }) => {
                    stop_all = is_general;
                    Some(Kept::Failed { title, reason })
                }
            };
            let result = match &kept {
                Some(kept) => self.keep_file(&work, kept),
                None => fs::remove_file(self.file(&work)),
            };
            if let Err(error) = result {
                self.log.problem("a timeline", &error);
            }
            {
                let mut state = self.state();
                state.writing = None;
                if stop_all {
                    state.waiting.clear();
                }
            }
            self.changed().await;
        }
    }

    /// `None` means that the owner stopped it.
    async fn write_one(&self, work: &Id, title: String) -> Result<Option<Written>, NotWritten> {
        let failed = |reason: &str| NotWritten {
            reason: reason.into(),
            is_general: true,
        };
        let key = self.keys.key(KeyName::Anthropic).ok().flatten();
        let key = key.ok_or_else(|| failed("There is no key for Claude now."))?;
        // An earlier draft stays until there is a better one.
        let before = fs::read(self.file(work)).ok();
        let note = Kept::Writing {
            title: title.clone(),
        };
        let game = self.game(work, title).await;
        let game = game.map_err(|_| failed("The library could not be used."))?;
        if before.is_none() {
            self.keep_file(work, &note)
                .map_err(|_| failed("The drive with your library can't be written to."))?;
        }
        let mut cents = 0.0;
        let result = tokio::select! {
            result = write(&self.site, &key, &game, &mut cents) => result.map(Some),
            () = self.stop.notified() => Ok(None),
        };
        if cents > 0.0 {
            let spent = {
                let mut state = self.state();
                state.spent.answers += 1;
                state.spent.cents += cents;
                state.spent
            };
            let text = serde_json::to_vec(&spent).unwrap_or_default();
            if let Err(error) = replace(&self.folder.join(SPENT), &text) {
                self.log.problem("what the timelines cost", &error);
            }
        }
        match (result, before) {
            (Ok(None), Some(before)) => {
                let kept = serde_json::from_slice(&before).ok();
                match kept {
                    Some(Kept::Draft {
                        story, left_out, ..
                    }) => Ok(Some(Written {
                        story: *story,
                        left_out,
                    })),
                    _ => Ok(None),
                }
            }
            (result, _) => result,
        }
    }

    async fn game(&self, work: &Id, title: String) -> Result<Game, LibraryError> {
        let mut library = self.library.lock().await;
        let profile = library.first_profile().await?;
        let mut facts = Vec::new();
        if let Some((_, detail)) = library.work(work, &profile).await? {
            let has = |provider| detail.sources.iter().any(|copy| copy.provider == provider);
            let stores = [(Provider::Steam, "Steam"), (Provider::Gog, "GOG")].into_iter();
            facts.extend(
                stores
                    .filter(|(provider, _)| has(*provider))
                    .map(|(_, name)| format!("The owner has it from {name}.")),
            );
        }
        let reading = library.history_of(work, &profile).await?;
        Ok(Game {
            work: work.clone(),
            title,
            history: reading.map(|reading| reading.history),
            facts,
        })
    }

    /// The games on the shelves that have no history, and nothing here or shared either.
    async fn without(&self) -> Result<Vec<(Id, String)>, TimelineError> {
        let filter = Filter {
            kind: Some(WorkKind::Game),
            ..Filter::default()
        };
        let mut library = self.library.lock().await;
        let page = library.browse(&filter, None, PAGE_LIMIT).await?;
        drop(library);
        let free = self.shared.without_cost().await?;
        let state = self.state();
        Ok(page
            .cards
            .into_iter()
            .filter(|card| card.history_id.is_none() && !free.contains(&card.id))
            .filter(|card| !state.has(&card.id) && !self.file(&card.id).exists())
            .map(|card| (card.id, card.title))
            .collect())
    }

    fn story(&self, work: &Id) -> Result<(Story, usize), TimelineError> {
        let text = match fs::read(self.file(work)) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(LibraryError::NotFound.into());
            }
            text => text?,
        };
        match serde_json::from_slice(&text).map_err(LibraryError::Json)? {
            Kept::Draft {
                story, left_out, ..
            } => Ok((*story, left_out)),
            _ => Err(LibraryError::NotFound.into()),
        }
    }

    /// By the name of the game. A file that can't be read is left alone.
    fn kept(&self) -> std::io::Result<Vec<(Id, Kept)>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let path = entry?.path();
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let is_json = path.extension().is_some_and(|ending| ending == "json");
            if let (true, Ok(work)) = (is_json, Id::try_from(name.into_owned()))
                && let Ok(kept) = serde_json::from_slice(&fs::read(&path)?)
            {
                found.push((work, kept));
            }
        }
        found.sort_by_cached_key(|(work, kept)| {
            let (Kept::Writing { title } | Kept::Draft { title, .. } | Kept::Failed { title, .. }) =
                kept;
            (domain::sort_title(title), work.clone())
        });
        Ok(found)
    }

    fn keep_file(&self, work: &Id, kept: &Kept) -> std::io::Result<()> {
        replace(&self.file(work), &serde_json::to_vec_pretty(kept)?)
    }

    fn file(&self, work: &Id) -> PathBuf {
        self.folder.join(format!("{work}.json"))
    }

    async fn changed(&self) {
        let result = self.library.lock().await.timelines_changed().await;
        if let Err(error) = result {
            self.log.problem("a timeline", &error);
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("nothing panics with this lock")
    }
}

impl State {
    fn has(&self, work: &Id) -> bool {
        let mut all = self.writing.iter().chain(&self.waiting);
        all.any(|(other, _)| other == work)
    }
}
