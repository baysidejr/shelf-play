//! Choosing the copy to start, and the receipts that keep one request from starting it twice.

use contracts::{Anchor, Choice, LaunchReceipt, LaunchRequest, LaunchState};
use domain::{Id, Provider};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::{Connection, Row};

use crate::browse::provider;
use crate::cartridges::{Approved, approval};
use crate::{Library, LibraryError, Result, announce, now, stored_id};

/// What asked for a launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Remote,
    History,
    Tag,
    Cartridge,
}

impl Origin {
    /// Somebody was looking at the TV app and pressed a button, so no game is in front of it.
    fn is_on_screen(self) -> bool {
        matches!(self, Self::Remote | Self::History)
    }
}

/// Where a copy is. The launcher finds the folder behind `root_ref` and checks it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub provider: Provider,
    pub external_id: String,
    pub root_ref: String,
    pub relative_path: String,
    /// Only for a cartridge, and only while the owner trusts it.
    pub cartridge: Option<Approved>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reserved {
    /// The caller has to start it now.
    New(LaunchReceipt, Installed),
    /// This was asked for before, or is already being played. Nothing more to do.
    Known(LaunchReceipt),
    Refused(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoSuchWork,
    /// The key belongs to an earlier, different request.
    KeyReused,
    /// Somebody has to choose, or none of the copies can start.
    Choose(Vec<Choice>),
    /// Something else is being played. Asking again with `instead_of` leaves it behind.
    Busy(Box<LaunchReceipt>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Settings {
    /// Starts the one copy that needs no store client, without asking.
    pub prefer_local: bool,
}

impl Library {
    /// Picks the copy and writes the launch down, or says why not. All in one transaction, so two
    /// buttons pressed together cannot both win.
    pub async fn reserve(
        &mut self,
        profile: &Id,
        key: &str,
        origin: Origin,
        request: &LaunchRequest,
    ) -> Result<Reserved> {
        let text = json!([origin, request]).to_string();
        let digest = packaging::digest(text.as_bytes())?;
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let earlier = sqlx::query(
            "SELECT id, request_digest FROM launch_intents
             WHERE profile_id = ? AND idempotency_key = ?",
        )
        .bind(profile.as_str())
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(row) = earlier {
            if row.try_get::<String, _>(1)? != digest {
                return Ok(Reserved::Refused(Refusal::KeyReused));
            }
            let id = stored_id(row.try_get(0)?)?;
            return Ok(Reserved::Known(receipt(&mut tx, &id).await?));
        }
        if let Some(playing) = playing(&mut tx, origin).await? {
            if playing.work_id == request.work_id {
                return Ok(Reserved::Known(playing));
            }
            // Two programs that start together would fight over the screen.
            let starting = matches!(
                playing.state,
                LaunchState::Reserved | LaunchState::Dispatching
            );
            if starting || request.instead_of.as_ref() != Some(&playing.id) {
                return Ok(Reserved::Refused(Refusal::Busy(Box::new(playing))));
            }
        }
        let known = sqlx::query("SELECT 1 FROM works WHERE id = ?")
            .bind(request.work_id.as_str())
            .fetch_optional(&mut *tx)
            .await?;
        if known.is_none() {
            return Ok(Reserved::Refused(Refusal::NoSuchWork));
        }
        let copies = copies(&mut tx, &request.work_id).await?;
        let Some(source) = pick(&mut tx, profile, request, &copies).await? else {
            return Ok(Reserved::Refused(Refusal::Choose(copies)));
        };

        // Whatever was handed to another program before is not in front any more.
        let left = sqlx::query_scalar(
            "SELECT id FROM launch_intents WHERE state IN ('handed_off', 'running')",
        )
        .fetch_all(&mut *tx)
        .await?;
        for id in left {
            set_state(&mut tx, &stored_id(id)?, LaunchState::Unknown, None).await?;
        }

        let row = sqlx::query(
            "SELECT i.id, s.provider, s.external_id, i.root_ref, i.relative_path
             FROM installations i JOIN sources s ON s.id = i.source_id
             WHERE s.id = ? AND i.available = 1 ORDER BY i.id LIMIT 1",
        )
        .bind(source.as_str())
        .fetch_one(&mut *tx)
        .await?;
        let installed = Installed {
            provider: provider(row.try_get(1)?)?,
            external_id: row.try_get(2)?,
            root_ref: row.try_get(3)?,
            relative_path: row.try_get(4)?,
            cartridge: approval(&mut tx, &source).await?,
        };
        let id: String = sqlx::query_scalar("SELECT 'run-' || lower(hex(randomblob(16)))")
            .fetch_one(&mut *tx)
            .await?;
        let anchor = request.return_to.as_ref().map(serde_json::to_string);
        sqlx::query(
            "INSERT INTO launch_intents (id, profile_id, idempotency_key, request_digest, origin,
                 work_id, source_id, installation_id, state, return_anchor_json, created_ms,
                 updated_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'reserved', ?9, ?10, ?10)",
        )
        .bind(&id)
        .bind(profile.as_str())
        .bind(key)
        .bind(digest)
        .bind(name(origin)?)
        .bind(request.work_id.as_str())
        .bind(source.as_str())
        .bind(row.try_get::<String, _>(0)?)
        .bind(anchor.transpose()?)
        .bind(now())
        .execute(&mut *tx)
        .await?;
        let receipt = receipt(&mut tx, &stored_id(id)?).await?;
        tx.commit().await?;
        Ok(Reserved::New(receipt, installed))
    }

    /// A launch of this profile.
    pub async fn launch(&mut self, profile: &Id, id: &Id) -> Result<LaunchReceipt> {
        let owner: Option<String> =
            sqlx::query_scalar("SELECT profile_id FROM launch_intents WHERE id = ?")
                .bind(id.as_str())
                .fetch_optional(&mut self.db)
                .await?;
        if owner.as_deref() != Some(profile.as_str()) {
            return Err(LibraryError::NotFound);
        }
        receipt(&mut self.db, id).await
    }

    /// The newest launch of anybody with its title, because there is one screen.
    pub async fn last_launch(&mut self) -> Result<Option<(Id, LaunchState, String)>> {
        let row = sqlx::query(
            "SELECT l.id, l.state, w.title FROM launch_intents l JOIN works w ON w.id = l.work_id
             ORDER BY l.rowid DESC LIMIT 1",
        )
        .fetch_optional(&mut self.db)
        .await?;
        row.map(|row| {
            let state = stored(row.try_get(1)?)?;
            Ok((stored_id(row.try_get(0)?)?, state, row.try_get(2)?))
        })
        .transpose()
    }

    /// Records what is known about a launch now.
    pub async fn advance(
        &mut self,
        id: &Id,
        to: LaunchState,
        error: Option<&str>,
    ) -> Result<LaunchReceipt> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let from = receipt(&mut tx, id).await?.state;
        if !may_follow(from, to) {
            return Err(LibraryError::Transition(from, to));
        }
        set_state(&mut tx, id, to, error).await?;
        let receipt = receipt(&mut tx, id).await?;
        tx.commit().await?;
        Ok(receipt)
    }

    /// Settles what an earlier run of the app left open. Starts nothing.
    pub async fn settle_launches(&mut self) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let open = sqlx::query(
            "SELECT id, state FROM launch_intents
             WHERE state IN ('reserved', 'dispatching', 'handed_off', 'running')",
        )
        .fetch_all(&mut *tx)
        .await?;
        for row in open {
            let id = stored_id(row.try_get(0)?)?;
            let (to, error) = match stored(row.try_get(1)?)? {
                LaunchState::Reserved => (LaunchState::Failed, Some("NOT_STARTED")),
                _ => (LaunchState::Unknown, None),
            };
            set_state(&mut tx, &id, to, error).await?;
        }
        Ok(tx.commit().await?)
    }

    /// Remembers a copy for this title.
    pub async fn prefer(&mut self, profile: &Id, source: &Id) -> Result<()> {
        let saved = sqlx::query(
            "INSERT INTO preferences (profile_id, work_id, provider, source_id)
             SELECT ?, work_id, provider, id FROM sources WHERE id = ?
             ON CONFLICT (profile_id, work_id)
             DO UPDATE SET provider = excluded.provider, source_id = excluded.source_id",
        )
        .bind(profile.as_str())
        .bind(source.as_str())
        .execute(&mut self.db)
        .await?;
        if saved.rows_affected() == 0 {
            return Err(LibraryError::NotFound);
        }
        Ok(())
    }

    pub async fn settings(&mut self, profile: &Id) -> Result<Settings> {
        settings(&mut self.db, profile).await
    }

    pub async fn set_settings(&mut self, profile: &Id, settings: &Settings) -> Result<()> {
        sqlx::query(
            "INSERT INTO profile_settings VALUES (?, ?)
             ON CONFLICT DO UPDATE SET settings_json = excluded.settings_json",
        )
        .bind(profile.as_str())
        .bind(serde_json::to_string(settings)?)
        .execute(&mut self.db)
        .await?;
        Ok(())
    }
}

/// The copy to start, or `None` when somebody has to choose.
async fn pick(
    db: &mut SqliteConnection,
    profile: &Id,
    request: &LaunchRequest,
    copies: &[Choice],
) -> Result<Option<Id>> {
    let only = |wanted: &dyn Fn(&Choice) -> bool| {
        let mut found = copies.iter().filter(|copy| copy.available && wanted(copy));
        match (found.next(), found.next()) {
            (Some(copy), None) => Some(copy.source_id.clone()),
            _ => None,
        }
    };
    if let Some(source) = &request.source_id {
        return Ok(only(&|copy| copy.source_id == *source));
    }
    // An event about one release never starts another one unasked.
    let asked = |copy: &Choice| {
        let edition = request.edition_id.as_ref();
        edition.is_none_or(|edition| copy.edition_id == *edition)
    };
    let preference = sqlx::query(
        "SELECT provider, source_id FROM preferences WHERE profile_id = ? AND work_id = ?",
    )
    .bind(profile.as_str())
    .bind(request.work_id.as_str())
    .fetch_optional(&mut *db)
    .await?;
    if let Some(row) = preference {
        let store = provider(row.try_get(0)?)?;
        let pinned: Option<String> = row.try_get(1)?;
        let preferred = |copy: &Choice| {
            copy.provider == store
                && pinned
                    .as_ref()
                    .is_none_or(|pinned| copy.source_id.as_str() == pinned)
        };
        // A preference for another release says nothing about the one this event asks for.
        if copies.iter().any(|copy| asked(copy) && preferred(copy)) {
            return Ok(only(&|copy| asked(copy) && preferred(copy)));
        }
    }
    if settings(db, profile).await?.prefer_local {
        let local = |copy: &Choice| asked(copy) && copy.provider != Provider::Steam;
        if copies.iter().any(|copy| copy.available && local(copy)) {
            return Ok(only(&local));
        }
    }
    Ok(only(&asked))
}

async fn copies(db: &mut SqliteConnection, work: &Id) -> Result<Vec<Choice>> {
    let rows = sqlx::query(
        "SELECT s.id, s.edition_id, s.provider, e.label, EXISTS (
             SELECT 1 FROM installations i WHERE i.source_id = s.id AND i.available = 1)
         FROM sources s JOIN editions e ON e.id = s.edition_id
         WHERE s.work_id = ? ORDER BY e.label, s.provider, s.id",
    )
    .bind(work.as_str())
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Choice {
                source_id: stored_id(row.try_get(0)?)?,
                edition_id: stored_id(row.try_get(1)?)?,
                provider: provider(row.try_get(2)?)?,
                label: row.try_get(3)?,
                available: row.try_get(4)?,
            })
        })
        .collect()
}

/// What is in front of the TV app, as far as anyone can tell. There is one screen, so this looks
/// at every profile.
async fn playing(db: &mut SqliteConnection, origin: Origin) -> Result<Option<LaunchReceipt>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{RECEIPT} WHERE state IN ('reserved', 'dispatching', 'handed_off', 'running')
         ORDER BY created_ms DESC, id"
    )))
    .fetch_all(db)
    .await?;
    for row in &rows {
        let found = to_receipt(row)?;
        // Store clients rarely say when a game ends. Whoever uses the TV app has come back from it.
        if found.state != LaunchState::HandedOff || !origin.is_on_screen() {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn may_follow(from: LaunchState, to: LaunchState) -> bool {
    use LaunchState::{Dispatching, Ended, Failed, HandedOff, Reserved, Running, Unknown};
    match from {
        Reserved => matches!(to, Dispatching | Failed),
        Dispatching => matches!(to, HandedOff | Running | Failed | Unknown),
        HandedOff => matches!(to, Running | Ended | Unknown),
        Running => matches!(to, Ended | Unknown),
        Unknown => matches!(to, Running | Ended),
        Ended | Failed => false,
    }
}

async fn set_state(
    db: &mut SqliteConnection,
    id: &Id,
    to: LaunchState,
    error: Option<&str>,
) -> Result<()> {
    let profile: String = sqlx::query_scalar(
        "UPDATE launch_intents SET state = ?, error_code = ?, updated_ms = ? WHERE id = ?
         RETURNING profile_id",
    )
    .bind(name(to)?)
    .bind(error)
    .bind(now())
    .bind(id.as_str())
    .fetch_one(&mut *db)
    .await?;
    let note = json!({ "entityId": id });
    announce(db, "launch.changed", Some(&profile), &note).await
}

const RECEIPT: &str = "SELECT id, state, work_id, source_id, return_anchor_json, error_code
    FROM launch_intents";

async fn receipt(db: &mut SqliteConnection, id: &Id) -> Result<LaunchReceipt> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!("{RECEIPT} WHERE id = ?")))
        .bind(id.as_str())
        .fetch_optional(db)
        .await?
        .ok_or(LibraryError::NotFound)?;
    to_receipt(&row)
}

fn to_receipt(row: &SqliteRow) -> Result<LaunchReceipt> {
    let anchor: Option<String> = row.try_get(4)?;
    Ok(LaunchReceipt {
        id: stored_id(row.try_get(0)?)?,
        state: stored(row.try_get(1)?)?,
        work_id: stored_id(row.try_get(2)?)?,
        source_id: stored_id(row.try_get(3)?)?,
        return_to: anchor
            .map(|text| serde_json::from_str::<Anchor>(&text))
            .transpose()?,
        error_code: row.try_get(5)?,
    })
}

async fn settings(db: &mut SqliteConnection, profile: &Id) -> Result<Settings> {
    let text: Option<String> =
        sqlx::query_scalar("SELECT settings_json FROM profile_settings WHERE profile_id = ?")
            .bind(profile.as_str())
            .fetch_optional(db)
            .await?;
    Ok(text
        .map(|text| serde_json::from_str(&text))
        .transpose()?
        .unwrap_or_default())
}

/// The name that the JSON form of a value has.
pub(crate) fn name(value: impl Serialize) -> Result<String> {
    Ok(serde_json::from_value(serde_json::to_value(value)?)?)
}

pub(crate) fn stored<T: DeserializeOwned>(name: String) -> Result<T> {
    Ok(serde_json::from_value(Value::String(name))?)
}
