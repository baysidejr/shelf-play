//! Joining two copies of one game that came from different stores, and taking them apart again.
//!
//! Similar names only ever make a suggestion. The owner decides.

use std::collections::{BTreeMap, BTreeSet};

use domain::Id;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteConnection;
use sqlx::{Connection, Row};

use crate::{Library, LibraryError, Result, now, scan, stored_id};

/// What a merge moves to the title that stays. Also the journal that undoes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub kind: String,
    pub title: String,
    pub sort_title: String,
    pub summary: Option<String>,
    pub editions: Vec<String>,
    /// Tags that name the title and no particular copy, as profile and digest.
    pub tags: Vec<(String, String)>,
    /// Launches that never got as far as a copy.
    pub launches: Vec<String>,
    pub pictures: Vec<(String, String)>,
    pub preferences: Vec<Preference>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preference {
    pub profile: String,
    pub provider: String,
    pub source: Option<String>,
    /// The profile already prefers a copy of the title that stays, so this one is set aside.
    pub dropped: bool,
}

impl Library {
    /// Pairs that may be one title. Nothing is joined until the owner says so.
    pub async fn suggestions(&mut self) -> Result<Vec<(Id, Id)>> {
        let mut tx = self.db.begin().await?;
        let different = sqlx::query("SELECT first_id, second_id FROM different_works")
            .fetch_all(&mut *tx)
            .await?
            .iter()
            .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
            .collect::<Result<BTreeSet<(String, String)>>>()?;
        let rows = sqlx::query("SELECT kind, sort_title, id FROM works ORDER BY id")
            .fetch_all(&mut *tx)
            .await?;
        let mut alike = BTreeMap::<(String, String), Vec<String>>::new();
        for row in &rows {
            let title: String = row.try_get(1)?;
            let letters: String = title.chars().filter(|c| c.is_alphanumeric()).collect();
            if !letters.is_empty() {
                let group = alike.entry((row.try_get(0)?, letters)).or_default();
                group.push(row.try_get(2)?);
            }
        }
        let mut pairs = Vec::new();
        for group in alike.values() {
            for (index, first) in group.iter().enumerate() {
                for second in &group[index + 1..] {
                    if !different.contains(&(first.clone(), second.clone())) {
                        pairs.push((stored_id(first.clone())?, stored_id(second.clone())?));
                    }
                }
            }
        }
        Ok(pairs)
    }

    /// Stops suggesting this pair.
    pub async fn keep_apart(&mut self, one: &Id, other: &Id) -> Result<()> {
        keep_apart(&mut self.db, one, other).await
    }

    /// What `merge` would do. Changes nothing.
    pub async fn preview_merge(&mut self, keep: &Id, absorb: &Id) -> Result<Moved> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let moved = merge(&mut tx, keep, absorb).await?;
        tx.rollback().await?;
        Ok(moved)
    }

    /// Makes the editions of `absorb` editions of `keep`. Returns a number that undoes it.
    pub async fn merge(&mut self, keep: &Id, absorb: &Id) -> Result<i64> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let moved = merge(&mut tx, keep, absorb).await?;
        let journal = sqlx::query_scalar(
            "INSERT INTO work_merges (kept_id, absorbed_id, moved_json, created_ms)
             VALUES (?, ?, ?, ?) RETURNING id",
        )
        .bind(keep.as_str())
        .bind(absorb.as_str())
        .bind(serde_json::to_string(&moved)?)
        .bind(now())
        .fetch_one(&mut *tx)
        .await?;
        scan::bump(&mut tx).await?;
        tx.commit().await?;
        Ok(journal)
    }

    /// Takes a merge apart, and does not suggest it again.
    pub async fn undo_merge(&mut self, journal: i64) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let row = sqlx::query(
            "UPDATE work_merges SET undone_ms = ? WHERE id = ? AND undone_ms IS NULL
             RETURNING kept_id, absorbed_id, moved_json",
        )
        .bind(now())
        .bind(journal)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(LibraryError::NotFound)?;
        let keep = stored_id(row.try_get(0)?)?;
        let absorbed = stored_id(row.try_get(1)?)?;
        let moved: Moved = serde_json::from_str(row.try_get(2)?)?;
        // The title may itself have been joined to another since. That has to be undone first.
        for edition in &moved.editions {
            let work: Option<String> =
                sqlx::query_scalar("SELECT work_id FROM editions WHERE id = ?")
                    .bind(edition)
                    .fetch_optional(&mut *tx)
                    .await?;
            if work.as_deref() != Some(keep.as_str()) {
                return Err(LibraryError::LaterMerge);
            }
        }
        separate(&mut tx, &keep, &absorbed, &moved).await?;
        keep_apart(&mut tx, &keep, &absorbed).await?;
        scan::bump(&mut tx).await?;
        Ok(tx.commit().await?)
    }
}

async fn merge(db: &mut SqliteConnection, keep: &Id, absorb: &Id) -> Result<Moved> {
    let (to, from) = (keep.as_str(), absorb.as_str());
    let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM works WHERE id IN (?, ?)")
        .bind(to)
        .bind(from)
        .fetch_all(&mut *db)
        .await?;
    match kinds.as_slice() {
        [one, other] if one == other => {}
        [_, _] => return Err(LibraryError::DifferentKinds),
        _ => return Err(LibraryError::NotFound),
    }
    // A published history names its game for good, so its title is the one that has to stay.
    let history: Option<String> = sqlx::query_scalar("SELECT id FROM histories WHERE work_id = ?")
        .bind(from)
        .fetch_optional(&mut *db)
        .await?;
    if let Some(history) = history {
        return Err(LibraryError::HasAnother(
            absorb.clone(),
            stored_id(history)?,
        ));
    }

    let row = sqlx::query("SELECT kind, title, sort_title, summary FROM works WHERE id = ?")
        .bind(from)
        .fetch_one(&mut *db)
        .await?;
    let preferences = sqlx::query(
        "SELECT profile_id, provider, source_id, EXISTS (
             SELECT 1 FROM preferences k WHERE k.profile_id = p.profile_id AND k.work_id = ?)
         FROM preferences p WHERE work_id = ? ORDER BY profile_id",
    )
    .bind(to)
    .bind(from)
    .fetch_all(&mut *db)
    .await?;
    let moved = Moved {
        kind: row.try_get(0)?,
        title: row.try_get(1)?,
        sort_title: row.try_get(2)?,
        summary: row.try_get(3)?,
        editions: list(
            db,
            "SELECT id FROM editions WHERE work_id = ? ORDER BY id",
            from,
        )
        .await?,
        launches: list(
            db,
            "SELECT id FROM launch_intents WHERE work_id = ? AND source_id IS NULL ORDER BY id",
            from,
        )
        .await?,
        tags: pairs(
            db,
            "SELECT profile_id, tag_digest FROM nfc_mappings
             WHERE work_id = ? AND source_id IS NULL ORDER BY 1, 2",
            from,
        )
        .await?,
        pictures: pairs(
            db,
            "SELECT role, asset_id FROM work_assets WHERE work_id = ? ORDER BY 1, 2",
            from,
        )
        .await?,
        preferences: preferences
            .iter()
            .map(|row| {
                Ok(Preference {
                    profile: row.try_get(0)?,
                    provider: row.try_get(1)?,
                    source: row.try_get(2)?,
                    dropped: row.try_get(3)?,
                })
            })
            .collect::<Result<_>>()?,
    };

    // Links between these tables are whole again before the transaction ends.
    run(db, "PRAGMA defer_foreign_keys = ON", &[]).await?;
    for dropped in moved.preferences.iter().filter(|p| p.dropped) {
        let query = "DELETE FROM preferences WHERE work_id = ? AND profile_id = ?";
        run(db, query, &[from, &dropped.profile]).await?;
    }
    for query in [
        "UPDATE editions SET work_id = ? WHERE work_id = ?",
        "UPDATE sources SET work_id = ? WHERE work_id = ?",
        "UPDATE preferences SET work_id = ? WHERE work_id = ?",
        "UPDATE nfc_mappings SET work_id = ? WHERE work_id = ?",
        "UPDATE launch_intents SET work_id = ? WHERE work_id = ?",
    ] {
        run(db, query, &[to, from]).await?;
    }
    run(db, "DELETE FROM work_assets WHERE work_id = ?", &[from]).await?;
    run(db, "DELETE FROM works WHERE id = ?", &[from]).await?;
    Ok(moved)
}

async fn separate(
    db: &mut SqliteConnection,
    keep: &Id,
    absorbed: &Id,
    moved: &Moved,
) -> Result<()> {
    let (from, to) = (keep.as_str(), absorbed.as_str());
    run(db, "PRAGMA defer_foreign_keys = ON", &[]).await?;
    sqlx::query("INSERT INTO works (id, kind, title, sort_title, summary) VALUES (?, ?, ?, ?, ?)")
        .bind(to)
        .bind(&moved.kind)
        .bind(&moved.title)
        .bind(&moved.sort_title)
        .bind(&moved.summary)
        .execute(&mut *db)
        .await?;
    for (role, asset) in &moved.pictures {
        let query = "INSERT INTO work_assets (work_id, role, asset_id) VALUES (?, ?, ?)";
        run(db, query, &[to, role, asset]).await?;
    }
    for edition in &moved.editions {
        for query in [
            "UPDATE editions SET work_id = ? WHERE id = ?",
            "UPDATE sources SET work_id = ? WHERE edition_id = ?",
        ] {
            run(db, query, &[to, edition]).await?;
        }
    }
    // Whatever names a copy follows the copy, even if it is newer than the merge.
    for table in ["preferences", "nfc_mappings", "launch_intents"] {
        let query = format!(
            "UPDATE {table} SET work_id = ?1 WHERE work_id = ?2
             AND source_id IN (SELECT id FROM sources WHERE work_id = ?1)"
        );
        run(db, &query, &[to, from]).await?;
    }
    for id in &moved.launches {
        let query = "UPDATE launch_intents SET work_id = ? WHERE id = ? AND work_id = ?";
        run(db, query, &[to, id, from]).await?;
    }
    for (profile, tag) in &moved.tags {
        let query = "UPDATE nfc_mappings SET work_id = ?
            WHERE profile_id = ? AND tag_digest = ? AND work_id = ? AND source_id IS NULL";
        run(db, query, &[to, profile, tag, from]).await?;
    }
    for old in &moved.preferences {
        if !old.dropped && old.source.is_none() {
            let query = "DELETE FROM preferences WHERE profile_id = ? AND work_id = ?
                AND provider = ? AND source_id IS NULL";
            run(db, query, &[&old.profile, from, &old.provider]).await?;
        }
        sqlx::query(
            "INSERT INTO preferences (profile_id, work_id, provider, source_id)
             VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(&old.profile)
        .bind(to)
        .bind(&old.provider)
        .bind(&old.source)
        .execute(&mut *db)
        .await?;
    }
    Ok(())
}

async fn keep_apart(db: &mut SqliteConnection, one: &Id, other: &Id) -> Result<()> {
    let (first, second) = if one < other {
        (one, other)
    } else {
        (other, one)
    };
    let query = "INSERT INTO different_works VALUES (?, ?) ON CONFLICT DO NOTHING";
    run(db, query, &[first.as_str(), second.as_str()]).await
}

async fn run(db: &mut SqliteConnection, query: &str, values: &[&str]) -> Result<()> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(query.to_owned()));
    for value in values {
        query = query.bind((*value).to_owned());
    }
    query.execute(db).await?;
    Ok(())
}

async fn list(db: &mut SqliteConnection, query: &'static str, work: &str) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar(query).bind(work).fetch_all(db).await?)
}

async fn pairs(
    db: &mut SqliteConnection,
    query: &'static str,
    work: &str,
) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(query).bind(work).fetch_all(db).await?)
}
