//! Which themes a profile wants to see. Themes themselves live outside the library.

use std::collections::BTreeSet;

use domain::{Id, Mode, Rotation};
use serde_json::json;
use sqlx::{Connection, Row};

use crate::{Library, LibraryError, Result, announce, stored_id};

impl Library {
    /// `None` until the owner has chosen something.
    pub async fn rotation(&mut self, profile: &Id) -> Result<Option<Rotation>> {
        let mut tx = self.db.begin().await?;
        let row = sqlx::query(
            "SELECT mode, fixed_theme_id, last_theme_id, period_key, avoid_repeat
             FROM theme_settings WHERE profile_id = ?",
        )
        .bind(profile.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let pool: Vec<String> =
            sqlx::query_scalar("SELECT theme_id FROM theme_pools WHERE profile_id = ?")
                .bind(profile.as_str())
                .fetch_all(&mut *tx)
                .await?;
        let optional = |index: usize| -> Result<Option<Id>> {
            let text: Option<String> = row.try_get(index)?;
            text.map(stored_id).transpose()
        };
        let mode = match row.try_get(0)? {
            "startup" => Mode::Startup,
            "daily" => Mode::Daily,
            "weekly" => Mode::Weekly,
            _ => Mode::Fixed(optional(1)?.ok_or(LibraryError::NotFound)?),
        };
        Ok(Some(Rotation {
            mode,
            pool: pool
                .into_iter()
                .map(stored_id)
                .collect::<Result<BTreeSet<_>>>()?,
            avoid_repeat: row.try_get(4)?,
            last: optional(2)?,
            period: row.try_get(3)?,
        }))
    }

    pub async fn set_rotation(&mut self, profile: &Id, rotation: &Rotation) -> Result<()> {
        let (mode, fixed) = match &rotation.mode {
            Mode::Fixed(id) => ("fixed", Some(id)),
            Mode::Startup => ("startup", None),
            Mode::Daily => ("daily", None),
            Mode::Weekly => ("weekly", None),
        };
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "INSERT INTO theme_settings
             (profile_id, mode, fixed_theme_id, last_theme_id, period_key, avoid_repeat)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT DO UPDATE SET mode = excluded.mode,
                 fixed_theme_id = excluded.fixed_theme_id, last_theme_id = excluded.last_theme_id,
                 period_key = excluded.period_key, avoid_repeat = excluded.avoid_repeat",
        )
        .bind(profile.as_str())
        .bind(mode)
        .bind(fixed.map(Id::as_str))
        .bind(rotation.last.as_ref().map(Id::as_str))
        .bind(&rotation.period)
        .bind(rotation.avoid_repeat)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM theme_pools WHERE profile_id = ?")
            .bind(profile.as_str())
            .execute(&mut *tx)
            .await?;
        for theme in &rotation.pool {
            sqlx::query("INSERT INTO theme_pools VALUES (?, ?)")
                .bind(profile.as_str())
                .bind(theme.as_str())
                .execute(&mut *tx)
                .await?;
        }
        announce(
            &mut tx,
            "appearance.changed",
            Some(profile.as_str()),
            &json!({}),
        )
        .await?;
        Ok(tx.commit().await?)
    }
}
