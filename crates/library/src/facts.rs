//! What stores and other collections say about the games: year, makers, genres, ratings and so on.

use domain::{About, Id, Origin, Provider};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};

use crate::browse::provider;
use crate::scan::bump;
use crate::{Library, LibraryError, Result, now, stored_id};

/// A copy of a game that an origin was not asked about, or so long ago that the answer is old.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unknown {
    pub source: Id,
    pub provider: Provider,
    pub external_id: String,
    pub title: String,
}

/// What an origin said about one copy. `None` when it does not know the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub source: Id,
    pub about: Option<About>,
}

impl Library {
    /// The copies of games to ask this origin about. Answers count for `fresh_ms`. The ones that nobody
    /// asked about come first.
    pub async fn without_facts(&mut self, origin: Origin, fresh_ms: i64) -> Result<Vec<Unknown>> {
        let rows = sqlx::query(
            "SELECT s.id, s.provider, s.external_id, w.title
             FROM sources s JOIN works w ON w.id = s.work_id
             LEFT JOIN source_facts f ON f.source_id = s.id AND f.origin = ?1
             WHERE w.kind = 'game' AND w.hidden = 0 AND coalesce(f.asked_ms, 0) < ?2
             ORDER BY coalesce(f.asked_ms, 0), w.sort_title, s.id",
        )
        .bind(origin.as_str())
        .bind(now() - fresh_ms)
        .fetch_all(&mut self.db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Unknown {
                    source: stored_id(row.try_get(0)?)?,
                    provider: provider(row.try_get(1)?)?,
                    external_id: row.try_get(2)?,
                    title: row.try_get(3)?,
                })
            })
            .collect()
    }

    /// Keeps the answers of an origin. One that knew a game once and does not any more changes nothing, because
    /// stores take old games off their lists.
    pub async fn keep_facts(&mut self, origin: Origin, answers: &[Asked]) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let mut changed = false;
        for answer in answers {
            let old: Option<Option<String>> = sqlx::query_scalar(
                "SELECT facts_json FROM source_facts WHERE source_id = ? AND origin = ?",
            )
            .bind(answer.source.as_str())
            .bind(origin.as_str())
            .fetch_optional(&mut *tx)
            .await?;
            let old = old.flatten();
            let new = answer.about.as_ref().map(serde_json::to_string);
            let new = new.transpose()?.or_else(|| old.clone());
            changed |= new != old;
            sqlx::query(
                "INSERT INTO source_facts (source_id, origin, asked_ms, facts_json) VALUES (?, ?, ?, ?)
                 ON CONFLICT DO UPDATE SET asked_ms = excluded.asked_ms, facts_json = excluded.facts_json",
            )
            .bind(answer.source.as_str())
            .bind(origin.as_str())
            .bind(now())
            .bind(new)
            .execute(&mut *tx)
            .await?;
        }
        if changed {
            bump(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }

    /// Every origin is asked again about this title. What they said stays until then.
    pub async fn ask_again(&mut self, work: &Id) -> Result<()> {
        let there: Option<i64> = sqlx::query_scalar("SELECT 1 FROM works WHERE id = ?")
            .bind(work.as_str())
            .fetch_optional(&mut self.db)
            .await?;
        there.ok_or(LibraryError::NotFound)?;
        sqlx::query(
            "UPDATE source_facts SET asked_ms = 0
             WHERE source_id IN (SELECT id FROM sources WHERE work_id = ?)",
        )
        .bind(work.as_str())
        .execute(&mut self.db)
        .await?;
        Ok(())
    }
}

/// All that is known about a title, from all of its copies.
pub(crate) async fn about(db: &mut SqliteConnection, work: &Id) -> Result<Option<About>> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT f.facts_json FROM source_facts f JOIN sources s ON s.id = f.source_id
         WHERE s.work_id = ? AND f.facts_json IS NOT NULL ORDER BY s.id",
    )
    .bind(work.as_str())
    .fetch_all(db)
    .await?;
    let mut all = rows
        .iter()
        // A later version of the app can have written more than this one understands.
        .filter_map(|text| serde_json::from_str::<About>(text).ok())
        .collect::<Vec<_>>();
    all.sort_by_key(|about| about.origins.first().copied());
    Ok(About::together(all))
}
