//! Drives that the owner approved as cartridges.

use domain::{Id, Provider, sort_title};
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::{Connection, Row};

use crate::scan::{bump, new_id};
use crate::{Library, LibraryError, Result, announce, now, stored_id};

/// What the owner approved. All of it has to be the same again before anything on the drive starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    /// The volume, whatever letter or folder it has at the moment.
    pub device: String,
    pub manifest_digest: String,
    /// JSON of the caller, who also knows how to start it.
    pub payload: String,
    /// The program, how it is started and what is in it.
    pub identity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cartridge {
    pub id: Id,
    pub work_id: Id,
    pub source_id: Id,
    pub approved: Approved,
}

/// The IDs that a new cartridge will have, for the file on the drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub cartridge_id: Id,
    pub work_id: Id,
    pub edition_id: Id,
    title: String,
}

const CARTRIDGE: &str = "SELECT c.id, s.work_id, s.id, c.device_ref, c.manifest_digest,
    p.payload_json, p.identity
    FROM trusted_cartridges c JOIN cartridge_payloads p ON p.cartridge_id = c.id
    JOIN sources s ON s.id = p.source_id WHERE c.revoked_ms IS NULL";

impl Library {
    /// The title that a store sells under this ID, if the library has it.
    pub async fn work_in_store(
        &mut self,
        provider: Provider,
        external: &str,
    ) -> Result<Option<Id>> {
        let found: Option<String> = sqlx::query_scalar(
            "SELECT work_id FROM sources WHERE provider = ? AND external_id = ?",
        )
        .bind(provider.as_str())
        .bind(external)
        .fetch_optional(&mut self.db)
        .await?;
        found.map(stored_id).transpose()
    }

    /// The only game with this title. Whether it is the same one is for the owner to say.
    pub async fn game_called(&mut self, title: &str) -> Result<Option<(Id, String)>> {
        let rows =
            sqlx::query("SELECT id, title FROM works WHERE kind = 'game' AND sort_title = ?")
                .bind(sort_title(title))
                .fetch_all(&mut self.db)
                .await?;
        match rows.as_slice() {
            [row] => Ok(Some((stored_id(row.try_get(0)?)?, row.try_get(1)?))),
            _ => Ok(None),
        }
    }

    /// Decides on the IDs of a cartridge. Changes nothing. Without `work` the game gets a title of its own.
    /// A drive that holds the same game as before keeps its IDs.
    pub async fn plan_cartridge(
        &mut self,
        device: &str,
        payload: &str,
        title: &str,
        work: Option<&Id>,
    ) -> Result<Planned> {
        let mut tx = self.db.begin().await?;
        let before = sqlx::query(
            "SELECT c.id, s.work_id, s.edition_id, e.label FROM trusted_cartridges c
             JOIN cartridge_payloads p ON p.cartridge_id = c.id
             JOIN sources s ON s.id = p.source_id JOIN editions e ON e.id = s.edition_id
             WHERE c.device_ref = ? AND p.payload_json = ?",
        )
        .bind(device)
        .bind(payload)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = before {
            let old = stored_id(row.try_get(1)?)?;
            if work.is_none_or(|work| *work == old) {
                return Ok(Planned {
                    cartridge_id: stored_id(row.try_get(0)?)?,
                    work_id: old,
                    edition_id: stored_id(row.try_get(2)?)?,
                    title: row.try_get(3)?,
                });
            }
        }
        if let Some(work) = work {
            let known = sqlx::query("SELECT 1 FROM works WHERE id = ? AND kind = 'game'")
                .bind(work.as_str())
                .fetch_optional(&mut *tx)
                .await?;
            known.ok_or(LibraryError::NotFound)?;
        }
        let moment = now().to_string();
        let identity = [device, payload, moment.as_str()];
        Ok(Planned {
            cartridge_id: new_id("c", &identity)?,
            work_id: match work {
                Some(work) => work.clone(),
                None => new_id("w", &identity)?,
            },
            edition_id: new_id("e", &identity)?,
            title: title.trim().to_owned(),
        })
    }

    /// Trusts a cartridge, and adds its game. Whatever was on that drive before is not trusted any more.
    pub async fn approve_cartridge(
        &mut self,
        planned: &Planned,
        approved: &Approved,
    ) -> Result<Cartridge> {
        let id = planned.cartridge_id.as_str();
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let others: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM trusted_cartridges WHERE device_ref = ? AND id <> ?",
        )
        .bind(&approved.device)
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        for other in others {
            // One drive is one cartridge.
            revoke(&mut tx, &other).await?;
            sqlx::query("UPDATE trusted_cartridges SET device_ref = 'before:' || id WHERE id = ?")
                .bind(&other)
                .execute(&mut *tx)
                .await?;
        }
        let (work, edition) = (planned.work_id.as_str(), planned.edition_id.as_str());
        sqlx::query(
            "INSERT INTO works (id, kind, title, sort_title) VALUES (?, 'game', ?, ?)
             ON CONFLICT DO NOTHING",
        )
        .bind(work)
        .bind(&planned.title)
        .bind(sort_title(&planned.title))
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO editions (id, work_id, label) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(edition)
        .bind(work)
        .bind(&planned.title)
        .execute(&mut *tx)
        .await?;
        let source = new_id("s", &[Provider::Cartridge.as_str(), id])?;
        sqlx::query(
            "INSERT INTO sources (id, edition_id, work_id, provider, external_id)
             VALUES (?, ?, ?, 'cartridge', ?) ON CONFLICT DO NOTHING",
        )
        .bind(source.as_str())
        .bind(edition)
        .bind(work)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO trusted_cartridges (id, device_ref, manifest_digest, approved_ms)
             VALUES (?, ?, ?, ?) ON CONFLICT (id) DO UPDATE SET revoked_ms = NULL,
                 manifest_digest = excluded.manifest_digest, approved_ms = excluded.approved_ms",
        )
        .bind(id)
        .bind(&approved.device)
        .bind(&approved.manifest_digest)
        .bind(now())
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO cartridge_payloads VALUES (?, ?, ?, ?)
             ON CONFLICT DO UPDATE SET identity = excluded.identity",
        )
        .bind(id)
        .bind(source.as_str())
        .bind(&approved.payload)
        .bind(&approved.identity)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO installations (id, source_id, root_ref, cartridge_id, relative_path, available)
             VALUES (?1, ?2, 'cartridge', ?3, ?3, 1) ON CONFLICT DO UPDATE SET available = 1",
        )
        .bind(new_id("i", &["cartridge", id])?.as_str())
        .bind(source.as_str())
        .bind(id)
        .execute(&mut *tx)
        .await?;
        bump(&mut tx).await?;
        let cartridge = find(&mut tx, &approved.device).await?;
        let cartridge = cartridge.ok_or(LibraryError::NotFound)?;
        tx.commit().await?;
        Ok(cartridge)
    }

    /// The approved cartridge on a volume. Says nothing about what is on it now.
    pub async fn cartridge_on(&mut self, device: &str) -> Result<Option<Cartridge>> {
        find(&mut self.db, device).await
    }

    /// Nothing on it starts any more until it is approved again. Its title and history stay.
    pub async fn revoke_cartridge(&mut self, id: &Id) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if !revoke(&mut tx, id.as_str()).await? {
            return Err(LibraryError::NotFound);
        }
        bump(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// Records which cartridges are connected and as they were approved. The others can't start.
    pub async fn cartridges_here(&mut self, here: &[Id]) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let rows = sqlx::query(
            "SELECT id, cartridge_id, available FROM installations WHERE cartridge_id IS NOT NULL",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut changed = false;
        for row in &rows {
            let (cartridge, was): (String, bool) = (row.try_get(1)?, row.try_get(2)?);
            let is = here.iter().any(|id| id.as_str() == cartridge);
            if is != was {
                sqlx::query("UPDATE installations SET available = ? WHERE id = ?")
                    .bind(is)
                    .bind(row.try_get::<String, _>(0)?)
                    .execute(&mut *tx)
                    .await?;
                changed = true;
            }
        }
        if changed {
            bump(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }

    /// Tells the TV app to look at the drives again.
    pub async fn devices_changed(&mut self) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        announce(&mut tx, "device.changed", None, &serde_json::json!({})).await?;
        Ok(tx.commit().await?)
    }

    /// Whether a program from this copy may still be running.
    pub async fn is_in_use(&mut self, source: &Id) -> Result<bool> {
        let found = sqlx::query(
            "SELECT 1 FROM launch_intents WHERE source_id = ?
             AND state IN ('reserved', 'dispatching', 'handed_off', 'running')",
        )
        .bind(source.as_str())
        .fetch_optional(&mut self.db)
        .await?;
        Ok(found.is_some())
    }
}

async fn revoke(db: &mut SqliteConnection, id: &str) -> Result<bool> {
    let revoked = sqlx::query(
        "UPDATE trusted_cartridges SET revoked_ms = max(approved_ms, ?)
         WHERE id = ? AND revoked_ms IS NULL",
    )
    .bind(now())
    .bind(id)
    .execute(&mut *db)
    .await?;
    sqlx::query("UPDATE installations SET available = 0 WHERE cartridge_id = ?")
        .bind(id)
        .execute(db)
        .await?;
    Ok(revoked.rows_affected() > 0)
}

async fn find(db: &mut SqliteConnection, device: &str) -> Result<Option<Cartridge>> {
    let query = format!("{CARTRIDGE} AND c.device_ref = ?");
    let row = sqlx::query(sqlx::AssertSqlSafe(query))
        .bind(device)
        .fetch_optional(db)
        .await?;
    row.as_ref().map(cartridge).transpose()
}

/// The approval behind an installed copy, unless it was taken back.
pub(crate) async fn approval(db: &mut SqliteConnection, source: &Id) -> Result<Option<Approved>> {
    let query = format!("{CARTRIDGE} AND s.id = ?");
    let row = sqlx::query(sqlx::AssertSqlSafe(query))
        .bind(source.as_str())
        .fetch_optional(db)
        .await?;
    Ok(row
        .as_ref()
        .map(cartridge)
        .transpose()?
        .map(|found| found.approved))
}

fn cartridge(row: &SqliteRow) -> Result<Cartridge> {
    Ok(Cartridge {
        id: stored_id(row.try_get(0)?)?,
        work_id: stored_id(row.try_get(1)?)?,
        source_id: stored_id(row.try_get(2)?)?,
        approved: Approved {
            device: row.try_get(3)?,
            manifest_digest: row.try_get(4)?,
            payload: row.try_get(5)?,
            identity: row.try_get(6)?,
        },
    })
}
