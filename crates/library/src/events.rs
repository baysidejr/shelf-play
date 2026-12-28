//! What changed, for everything that shows the library. An event only says what to read again, so
//! nothing happens twice when one is repeated or missed.

use std::path::PathBuf;

use contracts::{Change, Changes, Profile, Snapshot};
use domain::Id;
use serde::Deserialize;
use serde_json::json;
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};
use tokio::sync::watch;

use crate::{Library, LibraryError, Result, announce, now, stored_id};

const KEPT: i64 = 10_000;
const KEPT_MS: i64 = 24 * 60 * 60 * 1000;
const PER_READ: i64 = 256;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    entity_id: Option<Id>,
    revision: Option<i64>,
}

/// A picture on the disk.
#[derive(Debug)]
pub struct Picture {
    pub file: PathBuf,
    pub digest: String,
    pub media_type: String,
}

impl Library {
    /// Wakes up after every change. Reading what changed waits until the change is complete.
    pub fn watch(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// The profile that is used until the owner makes another one.
    pub async fn first_profile(&mut self) -> Result<Id> {
        let id: Option<String> =
            sqlx::query_scalar("SELECT id FROM profiles ORDER BY rowid LIMIT 1")
                .fetch_optional(&mut self.db)
                .await?;
        if let Some(id) = id {
            return stored_id(id);
        }
        sqlx::query("INSERT INTO profiles VALUES ('home', 'Home')")
            .execute(&mut self.db)
            .await?;
        stored_id("home".into())
    }

    /// Where a client starts. Everything is from one moment, so events after `seq` are news.
    pub async fn snapshot(&mut self, profile: &Id) -> Result<Snapshot> {
        let mut tx = self.db.begin().await?;
        let name = sqlx::query_scalar("SELECT name FROM profiles WHERE id = ?")
            .bind(profile.as_str())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(LibraryError::NotFound)?;
        let state = sqlx::query("SELECT epoch, generation FROM library_state")
            .fetch_one(&mut *tx)
            .await?;
        let anchor: Option<String> = sqlx::query_scalar(
            "SELECT return_anchor_json FROM launch_intents
             WHERE profile_id = ? AND state IN ('handed_off', 'running')
             ORDER BY created_ms DESC LIMIT 1",
        )
        .bind(profile.as_str())
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        Ok(Snapshot {
            profile: Profile {
                id: profile.clone(),
                name,
            },
            epoch: state.try_get(0)?,
            generation: state.try_get::<i64, _>(1)?.to_string(),
            seq: newest(&mut tx).await?.to_string(),
            return_to: anchor.as_deref().map(serde_json::from_str).transpose()?,
        })
    }

    /// The events after `seq` that concern a profile. The client has to start again from a
    /// snapshot when some of them are gone, or the library was restored.
    pub async fn changes_after(&mut self, profile: &Id, epoch: &str, seq: i64) -> Result<Changes> {
        let mut tx = self.db.begin().await?;
        let current: String = sqlx::query_scalar("SELECT epoch FROM library_state")
            .fetch_one(&mut *tx)
            .await?;
        let newest = newest(&mut tx).await?;
        let oldest: Option<i64> = sqlx::query_scalar("SELECT min(seq) FROM outbox")
            .fetch_one(&mut *tx)
            .await?;
        if epoch != current || seq > newest || seq + 1 < oldest.unwrap_or(newest + 1) {
            return Ok(Changes::ResyncRequired);
        }
        let rows = sqlx::query(
            "SELECT seq, topic, payload_json FROM outbox
             WHERE seq > ? AND (profile_id IS NULL OR profile_id = ?) ORDER BY seq LIMIT ?",
        )
        .bind(seq)
        .bind(profile.as_str())
        .bind(PER_READ)
        .fetch_all(&mut *tx)
        .await?;
        let mut last = newest;
        if rows.len() as i64 == PER_READ
            && let Some(row) = rows.last()
        {
            last = row.try_get(0)?;
        }
        let events = rows
            .iter()
            .map(|row| {
                let note: Note = serde_json::from_str(row.try_get(2)?)?;
                Ok(Change {
                    seq: row.try_get::<i64, _>(0)?.to_string(),
                    topic: row.try_get(1)?,
                    entity_id: note.entity_id,
                    revision: note.revision,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Changes::Events {
            seq: last.to_string(),
            events,
        })
    }

    /// Asks the TV app to come to the front. Returns the number of that event.
    pub async fn ask_home(&mut self) -> Result<i64> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        announce(&mut tx, "home.asked", None, &json!({})).await?;
        let seq = newest(&mut tx).await?;
        tx.commit().await?;
        Ok(seq)
    }

    /// Asks the TV app to close.
    pub async fn ask_to_close(&mut self) -> Result<()> {
        announce(&mut self.db, "app.closing", None, &json!({})).await
    }

    /// Tells the TV app that a timeline is being written, is ready or is gone.
    pub async fn timelines_changed(&mut self) -> Result<()> {
        announce(&mut self.db, "timeline.changed", None, &json!({})).await
    }

    /// Drops events that are older than a day or beyond the newest 10,000.
    pub async fn forget_old_events(&mut self) -> Result<()> {
        sqlx::query(
            "DELETE FROM outbox
             WHERE seq <= (SELECT max(seq) FROM outbox) - ? OR created_ms < ?",
        )
        .bind(KEPT)
        .bind(now() - KEPT_MS)
        .execute(&mut self.db)
        .await?;
        Ok(())
    }

    pub async fn picture(&mut self, asset: &Id) -> Result<Picture> {
        let row = sqlx::query("SELECT digest, media_type FROM assets WHERE id = ?")
            .bind(asset.as_str())
            .fetch_optional(&mut self.db)
            .await?
            .ok_or(LibraryError::NotFound)?;
        let digest: String = row.try_get(0)?;
        Ok(Picture {
            file: self.root.join("assets").join(&digest),
            digest,
            media_type: row.try_get(1)?,
        })
    }
}

/// The last number that was handed out, even if its event is gone.
async fn newest(db: &mut SqliteConnection) -> Result<i64> {
    let seq = sqlx::query_scalar("SELECT seq FROM sqlite_sequence WHERE name = 'outbox'")
        .fetch_optional(db)
        .await?;
    Ok(seq.unwrap_or(0))
}
