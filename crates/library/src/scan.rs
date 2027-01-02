//! Recording what a scan of a folder or store found.
//!
//! A scan only ever adds titles. A copy that a complete scan did not see becomes unavailable, and
//! its title, artwork and history stay.

use std::collections::BTreeSet;

use domain::{Found, Id, is_contained, sort_title};
use serde_json::json;
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};

use crate::{Library, LibraryError, Result, announce};

/// A scan that has started. Its results are refused once a newer one starts or the root goes away.
#[derive(Debug)]
pub struct Scan {
    root: String,
    number: i64,
    /// The installations seen so far.
    seen: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// How many entries had no title or ID, or a path that leaves the root.
    Recorded {
        skipped: usize,
    },
    Stale,
}

impl Library {
    /// `root` is the name of an approved folder or drive, never its path.
    pub async fn begin_scan(&mut self, root: &str) -> Result<Scan> {
        Ok(Scan {
            root: root.to_owned(),
            number: next_scan(&mut self.db, root).await?,
            seen: BTreeSet::new(),
        })
    }

    /// Records some of what a scan saw. Pass a large library in parts, so that other changes get
    /// their turn in between.
    pub async fn record(&mut self, scan: &mut Scan, found: &[Found]) -> Result<Outcome> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if !is_newest(&mut tx, scan).await? {
            return Ok(Outcome::Stale);
        }
        let mut seen = Vec::new();
        let mut changed = false;
        let mut skipped = 0;
        for item in found {
            let blank = item.title.trim().is_empty() || item.external_id.is_empty();
            if blank || !is_contained(&item.relative_path) {
                skipped += 1;
                continue;
            }
            let (installation, new) = record(&mut tx, &scan.root, item).await?;
            seen.push(installation);
            changed |= new;
        }
        if changed {
            bump(&mut tx).await?;
        }
        tx.commit().await?;
        scan.seen.extend(seen);
        Ok(Outcome::Recorded { skipped })
    }

    /// Only for a scan that read everything under its root: whatever it did not see is not
    /// installed there any more. A scan that failed is dropped instead.
    pub async fn finish_scan(&mut self, scan: Scan) -> Result<Outcome> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if !is_newest(&mut tx, &scan).await? {
            return Ok(Outcome::Stale);
        }
        let available: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM installations WHERE root_ref = ? AND available = 1
                 AND cartridge_id IS NULL",
        )
        .bind(&scan.root)
        .fetch_all(&mut *tx)
        .await?;
        let mut changed = false;
        for gone in available.iter().filter(|id| !scan.seen.contains(*id)) {
            sqlx::query("UPDATE installations SET available = 0 WHERE id = ?")
                .bind(gone)
                .execute(&mut *tx)
                .await?;
            changed = true;
        }
        if changed {
            bump(&mut tx).await?;
        }
        tx.commit().await?;
        Ok(Outcome::Recorded { skipped: 0 })
    }

    /// The drive or folder went away. Its copies cannot start until a scan sees them again.
    pub async fn root_gone(&mut self, root: &str) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        next_scan(&mut tx, root).await?;
        let gone = sqlx::query(
            "UPDATE installations SET available = 0 WHERE root_ref = ? AND available = 1
                 AND cartridge_id IS NULL",
        )
        .bind(root)
        .execute(&mut *tx)
        .await?;
        if gone.rows_affected() > 0 {
            bump(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }
}

impl Library {
    /// Before the first look at the disc drives, no disc is known to be there.
    pub async fn no_discs(&mut self) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let gone = sqlx::query(
            "UPDATE installations SET available = 0 WHERE available = 1
             AND source_id IN (SELECT id FROM sources WHERE provider = 'disc')",
        )
        .execute(&mut *tx)
        .await?;
        if gone.rows_affected() > 0 {
            bump(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }
}

async fn is_newest(db: &mut SqliteConnection, scan: &Scan) -> Result<bool> {
    let newest: Option<i64> = sqlx::query_scalar("SELECT scan FROM scan_roots WHERE root_ref = ?")
        .bind(&scan.root)
        .fetch_optional(db)
        .await?;
    Ok(newest == Some(scan.number))
}

async fn next_scan(db: &mut SqliteConnection, root: &str) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO scan_roots VALUES (?, 1)
         ON CONFLICT DO UPDATE SET scan = scan + 1 RETURNING scan",
    )
    .bind(root)
    .fetch_one(db)
    .await?)
}

/// Returns the installation, and whether anything about it is new.
pub(crate) async fn record(
    db: &mut SqliteConnection,
    root: &str,
    item: &Found,
) -> Result<(String, bool)> {
    let known: Option<String> =
        sqlx::query_scalar("SELECT id FROM sources WHERE provider = ? AND external_id = ?")
            .bind(item.provider.as_str())
            .bind(&item.external_id)
            .fetch_optional(&mut *db)
            .await?;
    let source = match known {
        // The title stays as it is, because the owner may have corrected it.
        Some(source) => source,
        None => add(db, item).await?,
    };
    let row = sqlx::query(
        "SELECT id, available FROM installations
         WHERE source_id = ? AND root_ref = ? AND relative_path = ?",
    )
    .bind(&source)
    .bind(root)
    .bind(&item.relative_path)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(row) = row {
        let id: String = row.try_get(0)?;
        let available: bool = row.try_get(1)?;
        if !available {
            sqlx::query("UPDATE installations SET available = 1 WHERE id = ?")
                .bind(&id)
                .execute(db)
                .await?;
        }
        return Ok((id, !available));
    }
    let id = new_id("i", &[&source, root, &item.relative_path])?.to_string();
    sqlx::query(
        "INSERT INTO installations (id, source_id, root_ref, relative_path, available)
         VALUES (?, ?, ?, ?, 1)",
    )
    .bind(&id)
    .bind(&source)
    .bind(root)
    .bind(&item.relative_path)
    .execute(db)
    .await?;
    Ok((id, true))
}

/// A copy nobody has seen before is a title of its own. Only the owner decides that two are one.
pub(crate) async fn add(db: &mut SqliteConnection, item: &Found) -> Result<String> {
    let identity = [item.provider.as_str(), &item.external_id];
    let work = new_id("w", &identity)?;
    let edition = new_id("e", &identity)?;
    let source = new_id("s", &identity)?;
    let title = item.title.trim();
    sqlx::query("INSERT INTO works (id, kind, title, sort_title) VALUES (?, ?, ?, ?)")
        .bind(work.as_str())
        .bind(item.kind.as_str())
        .bind(title)
        .bind(sort_title(title))
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO editions (id, work_id, label) VALUES (?, ?, ?)")
        .bind(edition.as_str())
        .bind(work.as_str())
        .bind(title)
        .execute(&mut *db)
        .await?;
    sqlx::query(
        "INSERT INTO sources (id, edition_id, work_id, provider, external_id)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(source.as_str())
    .bind(edition.as_str())
    .bind(work.as_str())
    .bind(item.provider.as_str())
    .bind(&item.external_id)
    .execute(db)
    .await?;
    Ok(source.into())
}

/// The same copy gets the same ID in every library, so that nothing depends on the scan order.
pub(crate) fn new_id(prefix: &str, parts: &[&str]) -> Result<Id> {
    let digest = packaging::digest(parts.join("\0").as_bytes())?;
    Id::try_from(format!("{prefix}-{}", &digest[..40]))
        .map_err(|error| LibraryError::Io(std::io::Error::other(error)))
}

/// Starts a new generation of the shelves.
pub(crate) async fn bump(db: &mut SqliteConnection) -> Result<()> {
    let generation: i64 = sqlx::query_scalar(
        "UPDATE library_state SET generation = generation + 1 RETURNING generation",
    )
    .fetch_one(&mut *db)
    .await?;
    announce(
        db,
        "library.changed",
        None,
        &json!({ "revision": generation }),
    )
    .await
}
