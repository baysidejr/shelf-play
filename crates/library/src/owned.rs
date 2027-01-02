//! The games of the owner's accounts at the stores. They are on the shelves like all others, also while they are
//! not installed.

use domain::{Found, Provider, WorkKind};
use sqlx::{Connection, Row};

use crate::browse::provider;
use crate::scan::{add, bump};
use crate::{Library, Result};

/// A game of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    /// The store's own number for it.
    pub external_id: String,
    pub title: String,
}

impl Library {
    /// Takes over all that an account has now. What it had before and has no more leaves the shelves, unless it
    /// is installed. Its histories and preferences stay, and are there again when the game comes back.
    pub async fn own(&mut self, store: Provider, games: &[Owned]) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let rows = sqlx::query("SELECT external_id, owned FROM sources WHERE provider = ?")
            .bind(store.as_str())
            .fetch_all(&mut *tx)
            .await?;
        let mut known = std::collections::HashMap::new();
        for row in rows {
            known.insert(
                row.try_get::<String, _>(0)?,
                row.try_get::<Option<bool>, _>(1)?,
            );
        }
        let mut changed = false;
        for game in games {
            if game.external_id.is_empty() || game.title.trim().is_empty() {
                continue;
            }
            match known.remove(&game.external_id) {
                Some(Some(true)) => continue,
                Some(_) => {}
                None => {
                    let found = Found {
                        kind: WorkKind::Game,
                        provider: store,
                        external_id: game.external_id.clone(),
                        title: game.title.clone(),
                        relative_path: String::new(),
                    };
                    add(&mut tx, &found).await?;
                }
            }
            set(&mut tx, store, &game.external_id, true).await?;
            changed = true;
        }
        for (gone, _) in known.iter().filter(|(_, owned)| **owned == Some(true)) {
            set(&mut tx, store, gone, false).await?;
            changed = true;
        }
        if changed {
            bump(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }

    /// The games of the stores without a cover, as the store and its number for each.
    pub async fn without_cover(&mut self) -> Result<Vec<(Provider, String)>> {
        let rows = sqlx::query(
            "SELECT s.provider, s.external_id FROM sources s JOIN works w ON w.id = s.work_id
             WHERE s.provider IN ('gog', 'steam') AND w.hidden = 0 AND s.owned IS NOT 0
             AND NOT EXISTS (SELECT 1 FROM work_assets a WHERE a.work_id = w.id AND a.role = 'cover')
             ORDER BY w.sort_title, s.id",
        )
        .fetch_all(&mut self.db)
        .await?;
        rows.iter()
            .map(|row| Ok((provider(row.try_get(0)?)?, row.try_get(1)?)))
            .collect()
    }
}

async fn set(
    db: &mut sqlx::sqlite::SqliteConnection,
    store: Provider,
    external_id: &str,
    owned: bool,
) -> Result<()> {
    sqlx::query("UPDATE sources SET owned = ? WHERE provider = ? AND external_id = ?")
        .bind(owned)
        .bind(store.as_str())
        .bind(external_id)
        .execute(db)
        .await?;
    Ok(())
}
