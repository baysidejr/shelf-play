//! Work that takes long and has to survive a restart, such as saving a disc.

use contracts::JobState;
use domain::{Found, Id};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::{Connection, Row};

use crate::launch::{name, stored};
use crate::scan::{bump, new_id, record};
use crate::{Library, LibraryError, Result, announce, now, stored_id};

const JOB: &str = "SELECT id, state, progress_pct, details_json, error_code FROM jobs";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: Id,
    pub state: JobState,
    pub percent: Option<u8>,
    /// Belongs to whoever does the work.
    pub details: Value,
    pub error: Option<String>,
}

impl Library {
    /// Writes a job down before any of it happens. The same key gives the same job, and `false`.
    pub async fn add_job(
        &mut self,
        profile: &Id,
        key: &str,
        kind: &str,
        details: &Value,
    ) -> Result<(Job, bool)> {
        let key = format!("{profile}/{kind}/{key}");
        let id = job_id(&key)?;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let added = sqlx::query(
            "INSERT INTO jobs (id, profile_id, kind, idempotency_key, state, details_json, updated_ms)
             VALUES (?, ?, ?, ?, 'queued', ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(id.as_str())
        .bind(profile.as_str())
        .bind(kind)
        .bind(&key)
        .bind(details.to_string())
        .bind(now())
        .execute(&mut *tx)
        .await?;
        let is_new = added.rows_affected() > 0;
        if is_new {
            tell(&mut tx, &id).await?;
        }
        let job = find(&mut tx, &id).await?;
        tx.commit().await?;
        Ok((job, is_new))
    }

    /// The ID that a job with this key has or would get.
    pub fn job_called(&self, profile: &Id, kind: &str, key: &str) -> Result<Id> {
        job_id(&format!("{profile}/{kind}/{key}"))
    }

    pub async fn job(&mut self, id: &Id) -> Result<Job> {
        find(&mut self.db, id).await
    }

    /// All jobs that the owner has not cleared away, oldest first.
    pub async fn jobs(&mut self) -> Result<Vec<Job>> {
        let query = format!("{JOB} WHERE state <> 'cleared' ORDER BY rowid");
        let rows = sqlx::query(sqlx::AssertSqlSafe(query))
            .fetch_all(&mut self.db)
            .await?;
        rows.iter().map(job).collect()
    }

    /// Moves a job on. A job that ended stays as it ended, except that it can be cleared away.
    pub async fn set_job(
        &mut self,
        id: &Id,
        state: JobState,
        percent: Option<u8>,
        error: Option<&str>,
    ) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        set(&mut tx, id, state, percent, error).await?;
        Ok(tx.commit().await?)
    }

    /// Adds the film that a job published, and completes the job, both or neither.
    pub async fn complete_job(&mut self, id: &Id, root: &str, film: &Found) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        record(&mut tx, root, film).await?;
        bump(&mut tx).await?;
        set(&mut tx, id, JobState::Completed, Some(100), None).await?;
        Ok(tx.commit().await?)
    }
}

fn job_id(key: &str) -> Result<Id> {
    new_id("job", &[key])
}

async fn set(
    db: &mut SqliteConnection,
    id: &Id,
    state: JobState,
    percent: Option<u8>,
    error: Option<&str>,
) -> Result<()> {
    let was = find(db, id).await?.state;
    if !was.is_active() && state != JobState::Cleared {
        return Err(LibraryError::NotFound);
    }
    sqlx::query(
        "UPDATE jobs SET state = ?, progress_pct = ?, error_code = ?, updated_ms = ? WHERE id = ?",
    )
    .bind(name(state)?)
    .bind(percent)
    .bind(error)
    .bind(now())
    .bind(id.as_str())
    .execute(&mut *db)
    .await?;
    tell(db, id).await
}

async fn tell(db: &mut SqliteConnection, id: &Id) -> Result<()> {
    announce(db, "job.changed", None, &json!({ "entityId": id })).await
}

async fn find(db: &mut SqliteConnection, id: &Id) -> Result<Job> {
    let query = format!("{JOB} WHERE id = ?");
    let row = sqlx::query(sqlx::AssertSqlSafe(query))
        .bind(id.as_str())
        .fetch_optional(db)
        .await?;
    job(&row.ok_or(LibraryError::NotFound)?)
}

fn job(row: &SqliteRow) -> Result<Job> {
    Ok(Job {
        id: stored_id(row.try_get(0)?)?,
        state: stored(row.try_get(1)?)?,
        percent: row.try_get(2)?,
        details: serde_json::from_str(row.try_get(3)?)?,
        error: row.try_get(4)?,
    })
}
