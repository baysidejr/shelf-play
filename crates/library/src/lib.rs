//! The library database. It holds the published histories and each profile's place in them so far.
//!
//! A published revision never changes. Publishing adds one and makes it the active revision in a
//! single transaction, so a reader sees either the old history or the new one.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{HistoryView, Place};
use domain::{Evidence, Id, Story};
use packaging::{Kind, PackageError};
use serde_json::{Value, json};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};
use tokio::sync::watch;

mod appearance;
mod browse;
mod cartridges;
mod event_pictures;
mod events;
mod facts;
mod jobs;
mod launch;
mod matches;
mod owned;
mod pictures;
mod scan;
mod stories;
mod tags;
mod upgrade;

pub use browse::{Cursor, Filter, PAGE_LIMIT, Page};
pub use cartridges::{Approved, Cartridge, Planned};
pub use event_pictures::{Illustrated, Illustration};
pub use events::Picture;
pub use facts::{Asked, Unknown};
pub use jobs::Job;
pub use launch::{Installed, Origin, Refusal, Reserved, Settings};
pub use matches::{Moved, Preference};
pub use owned::Owned;
pub use pictures::Shown;
pub use scan::{Outcome, Scan};
pub use stories::StoreGame;
pub use upgrade::{VERSION, copy_before_upgrade, copy_for_this_version, version_of};

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("the history has {} problem(s), the first at {}: {}", .0.len(), .0[0].path, .0[0].message)]
    Invalid(Vec<history_model::Issue>),
    #[error("the library has no game with the ID {0}")]
    NoSuchGame(Id),
    #[error("{0} already has the history {1}")]
    HasAnother(Id, Id),
    #[error("the history {0} is about another game")]
    AnotherGame(Id),
    #[error("the history changed. The active revision is {0:?}")]
    Changed(Option<u32>),
    #[error("there is no such revision, or it does not have that event")]
    NotFound,
    #[error("a newer version of the app made this library")]
    Newer,
    #[error("the library could not be upgraded and is unchanged: {cause}")]
    Upgrade {
        /// A checked copy from just before the upgrade.
        backup: PathBuf,
        cause: Box<LibraryError>,
    },
    #[error("a launch cannot go from {0:?} to {1:?}")]
    Transition(contracts::LaunchState, contracts::LaunchState),
    #[error("a game and a movie cannot be one title")]
    DifferentKinds,
    #[error("the title was joined to another one later. Undo that first")]
    LaterMerge,
    #[error("the library changed since this page was made. Start again from the first page")]
    StalePage,
    #[error("the library is damaged: {0}")]
    Damaged(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

type Result<T> = std::result::Result<T, LibraryError>;

/// A game's active history, as one profile sees it.
#[derive(Debug)]
pub struct Reading {
    pub history: Id,
    pub revision: u32,
    pub view: HistoryView,
}

pub struct Library {
    root: PathBuf,
    db: SqliteConnection,
    changed: watch::Sender<()>,
}

impl Library {
    /// Opens or creates the library in `root`, and upgrades one that an older app made.
    pub async fn open(root: &Path) -> Result<Self> {
        let mut db = upgrade::open(root).await?;
        let changed = watch::Sender::new(());
        let sender = changed.clone();
        db.lock_handle().await?.set_commit_hook(move || {
            sender.send_replace(());
            true
        });
        Ok(Self {
            root: root.to_owned(),
            db,
            changed,
        })
    }

    /// Replaces the library in `root` with a backup and opens it. Nothing else may have it open.
    pub async fn restore(root: &Path, backup: &Path) -> Result<Self> {
        upgrade::restore(root, backup).await?;
        Self::open(root).await
    }

    /// Changes with every restore. Whoever remembers another epoch has to read everything again.
    pub async fn epoch(&mut self) -> Result<String> {
        Ok(sqlx::query_scalar("SELECT epoch FROM library_state")
            .fetch_one(&mut self.db)
            .await?)
    }

    /// For the parts of the app that fill in games, profiles and copies.
    pub fn database(&mut self) -> &mut SqliteConnection {
        &mut self.db
    }

    /// Publishes a history package and makes it the active revision. `expected` is the active
    /// revision that the owner saw when they agreed. Returns the active revision, which stays the
    /// same when the package holds nothing new.
    pub async fn publish(&mut self, package: &Path, expected: Option<u32>) -> Result<(Id, u32)> {
        let staging = self.root.join("staging");
        remove(&staging)?;
        fs::create_dir_all(&staging)?;
        let staged = self.stage(package, &staging);
        remove(&staging)?;
        let (story, assets) = staged?;
        self.activate(&story, &assets, expected).await?;
        let revision = self
            .active_revision(&story.id)
            .await?
            .ok_or(LibraryError::NotFound)?;
        Ok((story.id, revision))
    }

    /// Publishes a history without pictures, by the same rules as a package.
    pub async fn publish_story(&mut self, story: &Story, expected: Option<u32>) -> Result<u32> {
        let issues = history_model::problems(&serde_json::to_value(story)?);
        if !issues.is_empty() {
            return Err(LibraryError::Invalid(issues));
        }
        self.activate(story, &[], expected).await?;
        let revision = self.active_revision(&story.id).await?;
        revision.ok_or(LibraryError::NotFound)
    }

    /// Checks the package and stores its pictures. A picture that ends up unused only wastes space.
    fn stage(&self, package: &Path, staging: &Path) -> Result<(Story, Vec<Asset>)> {
        let unpacked = packaging::unpack(Kind::History, package, staging)?;
        // Anyone can make a package, so the rules of an export apply again.
        let issues = history_model::problems(&unpacked.document);
        if !issues.is_empty() {
            return Err(LibraryError::Invalid(issues));
        }
        let mut story: Story = serde_json::from_value(unpacked.document)?;
        let mut names = BTreeMap::new();
        let mut assets = Vec::new();
        for entry in fs::read_dir(staging.join("assets"))? {
            let asset = self.keep(&entry?.path())?;
            names.insert(asset.name.clone(), asset.id.clone());
            assets.push(asset);
        }
        rename_assets(&mut story, &names)?;
        Ok((story, assets))
    }

    /// Two packages can use one name for different pictures, so the library names them by content.
    fn keep(&self, file: &Path) -> Result<Asset> {
        let part = |part: Option<&std::ffi::OsStr>| {
            part.unwrap_or_default().to_string_lossy().into_owned()
        };
        let extension = part(file.extension());
        let digest = packaging::digest(BufReader::new(File::open(file)?))?;
        let id = Id::try_from(format!("a-{}", &digest[..40]))
            .map_err(|error| std::io::Error::new(ErrorKind::InvalidData, error))?;
        let target = self.root.join("assets").join(&digest);
        if !target.exists() {
            // On the same volume as `assets`, so this happens in one step.
            fs::rename(file, &target)?;
        }
        Ok(Asset {
            name: part(file.file_stem()),
            id,
            bytes: i64::try_from(fs::metadata(&target)?.len()).unwrap_or(i64::MAX),
            media_type: match extension.as_str() {
                "png" => "image/png",
                "webp" => "image/webp",
                _ => "image/jpeg",
            },
            digest,
        })
    }

    async fn activate(
        &mut self,
        story: &Story,
        assets: &[Asset],
        expected: Option<u32>,
    ) -> Result<()> {
        // Sorted keys, so that two equal histories are equal text.
        let snapshot = sorted(serde_json::to_value(story)?).to_string();
        let (id, work) = (story.id.as_str(), story.work_id.as_str());
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let game = sqlx::query("SELECT 1 FROM works WHERE id = ? AND kind = 'game'")
            .bind(work)
            .fetch_optional(&mut *tx)
            .await?;
        if game.is_none() {
            return Err(LibraryError::NoSuchGame(story.work_id.clone()));
        }
        let known = sqlx::query(
            "SELECT id, work_id, active_revision FROM histories WHERE id = ? OR work_id = ?",
        )
        .bind(id)
        .bind(work)
        .fetch_all(&mut *tx)
        .await?;
        let mut active: Option<u32> = None;
        for row in &known {
            let (other, about): (String, String) = (row.try_get(0)?, row.try_get(1)?);
            if about != work {
                return Err(LibraryError::AnotherGame(story.id.clone()));
            }
            if other != id {
                return Err(LibraryError::HasAnother(
                    story.work_id.clone(),
                    stored_id(other)?,
                ));
            }
            active = row.try_get(2)?;
        }
        if active != expected {
            return Err(LibraryError::Changed(active));
        }
        let current: Option<String> = sqlx::query_scalar(
            "SELECT snapshot_json FROM history_revisions WHERE history_id = ? AND revision = ?",
        )
        .bind(id)
        .bind(active)
        .fetch_optional(&mut *tx)
        .await?;
        if current.as_ref() == Some(&snapshot) {
            return Ok(());
        }
        for asset in assets {
            keep_asset(&mut tx, asset).await?;
        }
        if known.is_empty() {
            sqlx::query("INSERT INTO histories (id, work_id) VALUES (?, ?)")
                .bind(id)
                .bind(work)
                .execute(&mut *tx)
                .await?;
        }
        let revision: u32 = sqlx::query_scalar(
            "SELECT coalesce(max(revision), 0) + 1 FROM history_revisions WHERE history_id = ?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO history_revisions
             (history_id, work_id, revision, created_ms, snapshot_json) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(work)
        .bind(revision)
        .bind(now())
        .bind(snapshot)
        .execute(&mut *tx)
        .await?;
        point_at(&mut tx, &story.id, revision).await?;
        Ok(tx.commit().await?)
    }

    /// Makes an earlier or later revision the active one.
    pub async fn select(
        &mut self,
        history: &Id,
        revision: u32,
        expected: Option<u32>,
    ) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        load(&mut tx, history, revision).await?;
        let active = active(&mut tx, history).await?;
        if active != expected {
            return Err(LibraryError::Changed(active));
        }
        if active != Some(revision) {
            point_at(&mut tx, history, revision).await?;
        }
        Ok(tx.commit().await?)
    }

    pub async fn active_revision(&mut self, history: &Id) -> Result<Option<u32>> {
        active(&mut self.db, history).await
    }

    /// The history of a game, whichever store or disc the copy came from. `None` means that nobody
    /// has written one.
    pub async fn history_of(&mut self, work: &Id, profile: &Id) -> Result<Option<Reading>> {
        // One transaction, so that a publication cannot come in between.
        let mut tx = self.db.begin().await?;
        let row = sqlx::query(
            "SELECT id, active_revision FROM histories
             WHERE work_id = ? AND active_revision IS NOT NULL",
        )
        .bind(work.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let history = stored_id(row.try_get(0)?)?;
        let revision = row.try_get(1)?;
        let story = load(&mut tx, &history, revision).await?;
        let mut view = HistoryView::new(&story);
        view.place = place(&mut tx, &history, &story, profile).await?;
        view.pictures = event_pictures::pictures(&mut tx, &history, &story).await?;
        Ok(Some(Reading {
            history,
            revision,
            view,
        }))
    }

    /// Records that a profile opened an event on purpose. `revision` is the one on their screen,
    /// which may no longer be the active one.
    pub async fn mark_read(
        &mut self,
        profile: &Id,
        history: &Id,
        revision: u32,
        event: &Id,
    ) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if !load(&mut tx, history, revision).await?.has_event(event) {
            return Err(LibraryError::NotFound);
        }
        // The order must hold even if the clock is set back.
        sqlx::query(
            "INSERT INTO history_progress (profile_id, history_id, event_id, revision, last_seen_ms)
             SELECT ?1, ?2, ?3, ?4, max(?5, coalesce(max(last_seen_ms), 0) + 1)
             FROM history_progress WHERE profile_id = ?1 AND history_id = ?2
             ON CONFLICT (profile_id, history_id, event_id)
             DO UPDATE SET revision = excluded.revision, last_seen_ms = excluded.last_seen_ms",
        )
        .bind(profile.as_str())
        .bind(history.as_str())
        .bind(event.as_str())
        .bind(revision)
        .bind(now())
        .execute(&mut *tx)
        .await?;
        Ok(tx.commit().await?)
    }
}

struct Asset {
    /// Its name in the package.
    name: String,
    id: Id,
    digest: String,
    media_type: &'static str,
    bytes: i64,
}

async fn keep_asset(db: &mut SqliteConnection, asset: &Asset) -> Result<()> {
    sqlx::query(
        "INSERT INTO assets (id, digest, media_type, byte_count) VALUES (?, ?, ?, ?)
         ON CONFLICT DO NOTHING",
    )
    .bind(asset.id.as_str())
    .bind(&asset.digest)
    .bind(asset.media_type)
    .bind(asset.bytes)
    .execute(db)
    .await?;
    Ok(())
}

fn rename_assets(story: &mut Story, names: &BTreeMap<String, Id>) -> Result<()> {
    let events = story.chapters.iter_mut().flat_map(|c| &mut c.events);
    for event in events {
        let cited = event.sources.iter_mut().filter_map(|source| match source {
            Evidence::Asset { asset_id, .. } => Some(asset_id),
            Evidence::Link { .. } => None,
        });
        let shown = event.artifacts.iter_mut().map(|item| &mut item.asset_id);
        for id in cited.chain(shown) {
            let Some(new) = names.get(id.as_str()) else {
                return Err(PackageError::Refused {
                    file: Kind::History.document().into(),
                    reason: format!("The file {id} is not in the package."),
                }
                .into());
            };
            *id = new.clone();
        }
    }
    Ok(())
}

async fn active(db: &mut SqliteConnection, history: &Id) -> Result<Option<u32>> {
    let found = sqlx::query_scalar("SELECT active_revision FROM histories WHERE id = ?")
        .bind(history.as_str())
        .fetch_optional(db)
        .await?;
    Ok(found.flatten())
}

async fn load(db: &mut SqliteConnection, history: &Id, revision: u32) -> Result<Story> {
    let snapshot: Option<String> = sqlx::query_scalar(
        "SELECT snapshot_json FROM history_revisions WHERE history_id = ? AND revision = ?",
    )
    .bind(history.as_str())
    .bind(revision)
    .fetch_optional(db)
    .await?;
    Ok(serde_json::from_str(
        &snapshot.ok_or(LibraryError::NotFound)?,
    )?)
}

/// Moves the active pointer, and leaves a note for everything that shows this history.
async fn point_at(db: &mut SqliteConnection, history: &Id, revision: u32) -> Result<()> {
    sqlx::query("UPDATE histories SET active_revision = ? WHERE id = ?")
        .bind(revision)
        .bind(history.as_str())
        .execute(&mut *db)
        .await?;
    let note = json!({ "entityId": history, "revision": revision });
    announce(db, "history.changed", None, &note).await?;
    // Cards say whether their game has a history.
    scan::bump(db).await
}

/// Leaves a note, in the transaction of the change itself, for everything that shows it.
async fn announce(
    db: &mut SqliteConnection,
    topic: &str,
    profile: Option<&str>,
    note: &Value,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO outbox (topic, profile_id, payload_json, created_ms) VALUES (?, ?, ?, ?)",
    )
    .bind(topic)
    .bind(profile)
    .bind(note.to_string())
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

async fn place(
    db: &mut SqliteConnection,
    history: &Id,
    story: &Story,
    profile: &Id,
) -> Result<Option<Place>> {
    let rows = sqlx::query_scalar(
        "SELECT event_id FROM history_progress WHERE profile_id = ? AND history_id = ?
         ORDER BY last_seen_ms DESC",
    )
    .bind(profile.as_str())
    .bind(history.as_str())
    .fetch_all(&mut *db)
    .await?;
    let seen: Vec<Id> = rows.into_iter().map(stored_id).collect::<Result<_>>()?;
    let Some(last) = seen.first() else {
        return Ok(None);
    };
    let read: BTreeSet<_> = seen.iter().filter(|id| story.has_event(id)).collect();
    let event = if story.has_event(last) {
        Some(last.clone())
    } else {
        // Its neighbors are the ones it had last.
        let old = last_with(db, history, last).await?;
        let old = old.as_ref().unwrap_or(story);
        story.resume(last, old).map(|event| event.id.clone())
    };
    Ok(event.map(|event_id| Place {
        replaced: event_id != *last,
        event_id,
        read: read.len(),
    }))
}

/// The newest revision that has an event.
async fn last_with(db: &mut SqliteConnection, history: &Id, event: &Id) -> Result<Option<Story>> {
    let snapshot: Option<String> = sqlx::query_scalar(
        "SELECT snapshot_json FROM history_revisions
         WHERE history_id = ? AND EXISTS (
             SELECT 1 FROM json_each(snapshot_json, '$.chapters') AS chapter,
                 json_each(chapter.value, '$.events') AS event
             WHERE json_extract(event.value, '$.id') = ?)
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(history.as_str())
    .bind(event.as_str())
    .fetch_optional(db)
    .await?;
    Ok(snapshot
        .map(|text| serde_json::from_str(&text))
        .transpose()?)
}

fn stored_id(text: String) -> Result<Id> {
    Id::try_from(text).map_err(|error| sqlx::Error::Decode(Box::new(error)).into())
}

fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let entries: BTreeMap<_, _> = map.into_iter().collect();
            entries
                .into_iter()
                .map(|(key, value)| (key, sorted(value)))
                .collect()
        }
        Value::Array(items) => items.into_iter().map(sorted).collect(),
        other => other,
    }
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    i64::try_from(since.unwrap_or_default().as_millis()).unwrap_or(i64::MAX)
}

fn remove(directory: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
