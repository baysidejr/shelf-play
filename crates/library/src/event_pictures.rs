//! Pictures that were found for the events of histories. The library keeps copies, apart from the histories.

use std::collections::BTreeMap;
use std::path::PathBuf;

use contracts::EventPicture;
use domain::{Id, Provider, Story};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};

use crate::scan::bump;
use crate::{Library, Result, keep_asset, load, now, stored_id};

/// A history that counts, and what was found for its events so far.
#[derive(Clone, Debug)]
pub struct Illustrated {
    pub story: Story,
    /// What GOG and Steam know the game by.
    pub numbers: Vec<(Provider, String)>,
    /// The events that somebody looked for lately, or that have a picture. The address is where it came from.
    pub done: BTreeMap<Id, Option<String>>,
}

/// A picture for one event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Illustration {
    pub file: PathBuf,
    pub address: String,
    /// Such as `Picture: example.com`.
    pub credit: String,
}

impl Library {
    /// The histories of the games on the shelves. A search that found nothing counts for `fresh_ms`.
    pub async fn illustrated(&mut self, fresh_ms: i64) -> Result<Vec<Illustrated>> {
        let mut tx = self.db.begin().await?;
        let rows = sqlx::query(
            "SELECT h.id, h.active_revision, h.work_id FROM histories h JOIN works w ON w.id = h.work_id
             WHERE h.active_revision IS NOT NULL AND w.hidden = 0 ORDER BY w.sort_title, h.id",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut found = Vec::new();
        for row in rows {
            let history = stored_id(row.try_get(0)?)?;
            let numbers = sqlx::query(
                "SELECT DISTINCT provider, external_id FROM sources
                 WHERE work_id = ? AND provider IN ('gog', 'steam') ORDER BY provider, external_id",
            )
            .bind(row.try_get::<String, _>(2)?)
            .fetch_all(&mut *tx)
            .await?;
            let numbers = numbers.iter().map(|row| {
                let provider = match row.try_get(0)? {
                    "gog" => Provider::Gog,
                    _ => Provider::Steam,
                };
                Ok((provider, row.try_get(1)?))
            });
            let numbers = numbers.collect::<Result<_>>()?;
            let done = sqlx::query(
                "SELECT event_id, address FROM event_pictures
                 WHERE history_id = ? AND (asset_id IS NOT NULL OR looked_ms >= ?)",
            )
            .bind(history.as_str())
            .bind(now() - fresh_ms)
            .fetch_all(&mut *tx)
            .await?;
            let done = done
                .iter()
                .map(|row| Ok((stored_id(row.try_get(0)?)?, row.try_get(1)?)));
            found.push(Illustrated {
                numbers,
                done: done.collect::<Result<_>>()?,
                story: load(&mut tx, &history, row.try_get(1)?).await?,
            });
        }
        Ok(found)
    }

    /// Copies a picture for one event. Says `false` for a file that is no good picture, and for a picture that
    /// another event of this history has already.
    pub async fn illustrate(
        &mut self,
        history: &Id,
        event: &Id,
        found: &Illustration,
    ) -> Result<bool> {
        let Some(asset) = self.copy(&found.file)? else {
            return Ok(false);
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let taken: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM event_pictures WHERE history_id = ? AND asset_id = ? AND event_id <> ?",
        )
        .bind(history.as_str())
        .bind(asset.id.as_str())
        .bind(event.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        if taken.is_some() {
            return Ok(false);
        }
        keep_asset(&mut tx, &asset).await?;
        sqlx::query(
            "INSERT OR REPLACE INTO event_pictures
             (history_id, event_id, looked_ms, asset_id, address, credit) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(history.as_str())
        .bind(event.as_str())
        .bind(now())
        .bind(asset.id.as_str())
        .bind(&found.address)
        .bind(&found.credit)
        .execute(&mut *tx)
        .await?;
        bump(&mut tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Remembers that there is no picture for an event, so that nobody looks again so soon.
    pub async fn without_picture(&mut self, history: &Id, event: &Id) -> Result<()> {
        sqlx::query(
            "INSERT INTO event_pictures (history_id, event_id, looked_ms) VALUES (?, ?, ?)
             ON CONFLICT DO UPDATE SET looked_ms = excluded.looked_ms",
        )
        .bind(history.as_str())
        .bind(event.as_str())
        .bind(now())
        .execute(&mut self.db)
        .await?;
        Ok(())
    }
}

/// What was found for the events that a history has now.
pub(crate) async fn pictures(
    db: &mut SqliteConnection,
    history: &Id,
    story: &Story,
) -> Result<BTreeMap<Id, EventPicture>> {
    let rows = sqlx::query(
        "SELECT event_id, asset_id, credit FROM event_pictures
         WHERE history_id = ? AND asset_id IS NOT NULL",
    )
    .bind(history.as_str())
    .fetch_all(db)
    .await?;
    let mut found = BTreeMap::new();
    for row in rows {
        let event = stored_id(row.try_get(0)?)?;
        if story.has_event(&event) {
            let picture = EventPicture {
                asset_id: stored_id(row.try_get(1)?)?,
                credit: row.try_get(2)?,
            };
            found.insert(event, picture);
        }
    }
    Ok(found)
}
