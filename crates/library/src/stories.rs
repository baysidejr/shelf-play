//! What the shared timelines need to know about the games on the shelves.

use domain::{Id, Provider, Story};
use sqlx::{Connection, Row};

use crate::{Library, Result, load, stored_id};

/// A game with the numbers that stores know it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreGame {
    pub work: Id,
    pub title: String,
    /// Its history, and the revision that counts.
    pub history: Option<(Id, u32)>,
    pub numbers: Vec<(Provider, String)>,
}

impl Library {
    /// The games on the shelves that came from GOG or Steam.
    pub async fn store_games(&mut self) -> Result<Vec<StoreGame>> {
        let rows = sqlx::query(
            "SELECT w.id, w.title, h.id, h.active_revision, s.provider, s.external_id
             FROM works w JOIN sources s ON s.work_id = w.id
             LEFT JOIN histories h ON h.work_id = w.id AND h.active_revision IS NOT NULL
             WHERE w.kind = 'game' AND w.hidden = 0 AND s.provider IN ('gog', 'steam')
             ORDER BY w.id, s.provider, s.external_id",
        )
        .fetch_all(&mut self.db)
        .await?;
        let mut games: Vec<StoreGame> = Vec::new();
        for row in rows {
            let work = stored_id(row.try_get(0)?)?;
            let provider = match row.try_get(4)? {
                "gog" => Provider::Gog,
                _ => Provider::Steam,
            };
            let number = (provider, row.try_get(5)?);
            if let Some(last) = games.last_mut().filter(|last| last.work == work) {
                last.numbers.push(number);
                continue;
            }
            let history: Option<String> = row.try_get(2)?;
            let history = match history {
                Some(id) => Some((stored_id(id)?, row.try_get(3)?)),
                None => None,
            };
            games.push(StoreGame {
                work,
                title: row.try_get(1)?,
                history,
                numbers: vec![number],
            });
        }
        Ok(games)
    }

    pub async fn story(&mut self, history: &Id, revision: u32) -> Result<Story> {
        let mut tx = self.db.begin().await?;
        load(&mut tx, history, revision).await
    }
}
