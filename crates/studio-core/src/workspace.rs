use std::fs::{File, TryLockError};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqliteRow};
use sqlx::{ConnectOptions, Connection, Row};
use tokio::sync::{Mutex, watch};

use crate::change::Change;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;

use crate::diff::{Difference, changed_ids, diff};
use crate::document::{Kind, digest, has_errors, normalize};
use crate::import;
use crate::package::Package;
use crate::preview::Previewer;
use crate::{Asset, Problem, StudioError, assets};

const MAX_ISSUES: usize = 256;
const MAX_CHANGES: usize = 64;
const MAX_INPUTS: usize = 128;
const MAX_REVISION: u32 = i32::MAX as u32;
const MAX_NOTICES: u32 = 256;
/// Bumped when `journal.sql` changes shape.
const JOURNAL_VERSION: i64 = 1;

type Result<T> = std::result::Result<T, StudioError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Grant {
    Read,
    Edit,
    Export,
}

/// Who is asking, and what the host lets them do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Caller {
    pub name: String,
    pub grants: Vec<Grant>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub project_id: String,
    pub revision: u32,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    #[serde(flatten)]
    pub saved: Saved,
    pub changed_ids: Vec<String>,
    pub issues: Vec<Problem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(flatten)]
    pub saved: Saved,
    /// `null` until the first complete document.
    pub document: Value,
}

/// Tells open editors that a project has moved on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub sequence: i64,
    pub project_id: String,
    pub revision: u32,
    pub caller: String,
    pub changed_ids: Vec<String>,
}

/// An entry in the project browser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub project_id: String,
    pub kind: String,
    pub revision: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    project_id: String,
    kind: Kind,
    operation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    project_id: String,
    revision: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Apply {
    project_id: String,
    base_revision: u32,
    operation_id: String,
    changes: Vec<Change>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Compare {
    project_id: String,
    from_revision: u32,
    to_revision: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Validate {
    project_id: String,
    revision: u32,
    /// Checked, but every sample has the same rules.
    #[serde(rename = "fixture")]
    _fixture: theme_model::Fixture,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Preview {
    project_id: String,
    revision: u32,
    fixture: theme_model::Fixture,
    screen_id: String,
    width: u32,
    height: u32,
    time_ms: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Simulate {
    project_id: String,
    revision: u32,
    fixture: theme_model::Fixture,
    screen_id: String,
    inputs: Vec<Input>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Input {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Play,
    Menu,
    Tag,
    Backup,
    Insert,
    Remove,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Export {
    project_id: String,
    revision: u32,
    operation_id: String,
}

/// A package in the workspace. Nothing has been installed.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Exported {
    #[serde(flatten)]
    saved: Saved,
    package_id: String,
    package_digest: String,
    issues: Vec<Problem>,
}

/// What a preview draws.
struct Shown {
    saved: Saved,
    theme: Value,
    /// `null` for a theme, which shows the sample's own histories.
    history: Value,
    issues: Vec<Problem>,
}

static BUILT_IN_THEME: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../themes/stadia.theme.json"))
        .expect("the bundled theme is JSON")
});

/// Whether a revision could be exported, and what stands in the way.
#[derive(Serialize)]
struct Report {
    #[serde(flatten)]
    saved: Saved,
    valid: bool,
    issues: Vec<Problem>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Undo,
    Redo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revert {
    project_id: String,
    base_revision: u32,
    operation_id: String,
    direction: Direction,
}

/// One directory of projects. Holding it open keeps every other process out.
pub struct Workspace {
    db: Mutex<SqliteConnection>,
    latest: watch::Sender<i64>,
    assets: PathBuf,
    packages: PathBuf,
    previewer: Previewer,
    _lock: File,
}

/// A stored revision.
struct Stored {
    digest: String,
    document: Value,
    undo_to: Option<u32>,
    redo_to: Option<u32>,
}

/// One line of the journal.
struct Entry<'a> {
    project: &'a str,
    operation: &'a str,
    caller: &'a str,
    tool: &'a str,
    request: &'a str,
    parent: Option<u32>,
    revision: u32,
    changed_ids: &'a [String],
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("another authoring service already has this workspace open")]
    InUse,
    #[error("this workspace was made by a newer version")]
    Newer,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Storage(#[from] sqlx::Error),
}

impl Workspace {
    /// Opens the store in `directory`, which must exist.
    pub async fn open(directory: &Path) -> std::result::Result<Self, OpenError> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(directory.join("studio.lock"))?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => OpenError::InUse,
            TryLockError::Error(error) => error.into(),
        })?;
        let mut db = SqliteConnectOptions::new()
            .filename(directory.join("studio.db"))
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .connect()
            .await?;
        let version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut db)
            .await?;
        if version > JOURNAL_VERSION {
            return Err(OpenError::Newer);
        }
        sqlx::raw_sql(include_str!("journal.sql"))
            .execute(&mut db)
            .await?;
        sqlx::raw_sql("PRAGMA user_version = 1")
            .execute(&mut db)
            .await?;
        let latest: i64 = sqlx::query_scalar("SELECT coalesce(max(sequence), 0) FROM operations")
            .fetch_one(&mut db)
            .await?;
        Ok(Self {
            db: Mutex::new(db),
            latest: watch::Sender::new(latest),
            assets: directory.join("assets"),
            packages: directory.join("packages"),
            previewer: Previewer::new(directory.join("preview")),
            _lock: lock,
        })
    }

    /// Runs one authoring tool. Every editor goes through here.
    pub async fn call(&self, caller: &Caller, tool: &str, arguments: Value) -> Result<Value> {
        let needed = match tool {
            "studio_read" | "studio_diff" | "studio_validate" | "studio_preview"
            | "studio_simulate" => Grant::Read,
            "studio_create" | "studio_apply" | "studio_revert" => Grant::Edit,
            "studio_export" => Grant::Export,
            _ => {
                let message = format!("The authoring service has no tool named {tool:?}.");
                return Err(StudioError::new("UNKNOWN_TOOL", message));
            }
        };
        if !caller.grants.contains(&needed) {
            let message = format!("{tool} needs a grant that this client was not given.");
            return Err(StudioError::new("FORBIDDEN", message));
        }
        let request = normalize(arguments.clone()).to_string();
        let caller = &caller.name;
        match tool {
            "studio_create" => reply(self.create(caller, &request, parse(arguments)?).await?),
            "studio_read" => reply(self.read(parse(arguments)?).await?),
            "studio_diff" => {
                let changes = self.compare(parse(arguments)?).await?;
                reply(json!({ "changes": changes }))
            }
            "studio_validate" => reply(self.validate(parse(arguments)?).await?),
            "studio_preview" => self.preview(parse(arguments)?).await,
            "studio_simulate" => self.simulate(parse(arguments)?).await,
            "studio_apply" => reply(self.apply(caller, &request, parse(arguments)?).await?),
            "studio_export" => reply(self.export(caller, &request, parse(arguments)?).await?),
            _ => reply(self.revert(caller, &request, parse(arguments)?).await?),
        }
    }

    /// Committed operations after `sequence`, oldest first. Waits for one if there are none.
    pub async fn changes_after(&self, sequence: i64) -> Result<Vec<Notice>> {
        let mut latest = self.latest.subscribe();
        // The sender lives as long as `self`.
        let _ = latest.wait_for(|newest| *newest > sequence).await;
        let mut db = self.db.lock().await;
        let rows = sqlx::query(
            "SELECT sequence, project_id, revision, caller, changed_ids FROM operations
             WHERE sequence > ? AND tool <> 'studio_export' ORDER BY sequence LIMIT ?",
        )
        .bind(sequence)
        .bind(MAX_NOTICES)
        .fetch_all(&mut *db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Notice {
                    sequence: row.try_get("sequence")?,
                    project_id: row.try_get("project_id")?,
                    revision: row.try_get("revision")?,
                    caller: row.try_get("caller")?,
                    changed_ids: stored_json(row, "changed_ids")?,
                })
            })
            .collect()
    }

    /// Every project, most recently changed first.
    pub async fn projects(&self) -> Result<Vec<Project>> {
        let mut db = self.db.lock().await;
        let rows = sqlx::query(
            "SELECT id, kind, head FROM projects ORDER BY
             (SELECT max(sequence) FROM operations WHERE project_id = id) DESC",
        )
        .fetch_all(&mut *db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Project {
                    project_id: row.try_get("id")?,
                    kind: row.try_get("kind")?,
                    revision: row.try_get("head")?,
                })
            })
            .collect()
    }

    /// The files that a person has approved for use in themes.
    pub fn assets(&self) -> Result<Vec<Asset>> {
        assets::list(&self.assets).map_err(|error| {
            eprintln!("studio-core: the assets directory is unreadable: {error}");
            StudioError {
                retryable: true,
                ..StudioError::new("STORAGE_FAILED", "The approved assets could not be listed.")
            }
        })
    }

    /// Where to start listening from.
    pub fn latest_change(&self) -> i64 {
        *self.latest.borrow()
    }

    async fn create(&self, caller: &str, request: &str, input: Create) -> Result<Saved> {
        check_id("projectId", &input.project_id)?;
        check_id("operationId", &input.operation_id)?;
        let mut db = self.db.lock().await;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (project, operation) = (&input.project_id, &input.operation_id);
        if let Some(saved) = receipt(&mut tx, project, operation, "studio_create", request).await? {
            return Ok(saved);
        }
        if find_project(&mut tx, project).await?.is_some() {
            let message = format!("The project {project:?} already exists.");
            return Err(StudioError::new("PROJECT_EXISTS", message));
        }
        sqlx::query("INSERT INTO projects (id, kind, head) VALUES (?, ?, 0)")
            .bind(project)
            .bind(input.kind.name())
            .execute(&mut *tx)
            .await?;
        let saved = Saved {
            project_id: project.clone(),
            revision: 0,
            digest: digest(&Value::Null),
        };
        let entry = Entry {
            project,
            operation,
            caller,
            tool: "studio_create",
            request,
            parent: None,
            revision: 0,
            changed_ids: &[],
        };
        let stored = Stored {
            digest: saved.digest.clone(),
            document: Value::Null,
            undo_to: None,
            redo_to: None,
        };
        let sequence = write(&mut tx, entry, stored, &saved).await?;
        tx.commit().await?;
        self.latest.send_replace(sequence);
        Ok(saved)
    }

    async fn read(&self, input: Read) -> Result<Snapshot> {
        let mut db = self.db.lock().await;
        let (_, head) = project(&mut db, &input.project_id).await?;
        let revision = input.revision.unwrap_or(head);
        let stored = load(&mut db, &input.project_id, revision).await?;
        Ok(Snapshot {
            saved: Saved {
                project_id: input.project_id,
                revision,
                digest: stored.digest,
            },
            document: stored.document,
        })
    }

    async fn compare(&self, input: Compare) -> Result<Vec<Difference>> {
        let mut db = self.db.lock().await;
        let (kind, _) = project(&mut db, &input.project_id).await?;
        let from = load(&mut db, &input.project_id, input.from_revision).await?;
        let to = load(&mut db, &input.project_id, input.to_revision).await?;
        Ok(diff(kind, &from.document, &to.document))
    }

    async fn validate(&self, input: Validate) -> Result<Report> {
        let mut db = self.db.lock().await;
        let (kind, _) = project(&mut db, &input.project_id).await?;
        let stored = load(&mut db, &input.project_id, input.revision).await?;
        drop(db);
        let mut issues = self.issues(kind, &stored.document)?;
        issues.truncate(MAX_ISSUES);
        Ok(Report {
            saved: Saved {
                project_id: input.project_id,
                revision: input.revision,
                digest: stored.digest,
            },
            valid: issues.is_empty(),
            issues,
        })
    }

    /// Everything that would block an export.
    fn issues(&self, kind: Kind, document: &Value) -> Result<Vec<Problem>> {
        if document.is_null() {
            return Ok(vec![Problem::error(
                "",
                "This project has no document yet.",
                "Send a complete document with set_document.",
            )]);
        }
        let mut issues = kind.problems(document);
        issues.extend(assets::missing(document, &self.assets()?));
        Ok(issues)
    }

    /// Draws one frame. `image` holds the PNG as Base64.
    async fn preview(&self, input: Preview) -> Result<Value> {
        check_range("width", input.width, 640..=3840)?;
        check_range("height", input.height, 360..=2160)?;
        check_range("timeMs", input.time_ms, 0..=60_000)?;
        let shown = self
            .shown(input.project_id, input.revision, &input.screen_id)
            .await?;
        let mut issues = shown.issues;
        issues.truncate(MAX_ISSUES);
        let job = json!({
            "assets": self.assets, "document": shown.theme, "history": shown.history, "fixture": input.fixture, "screenId": input.screen_id,
            "width": input.width, "height": input.height, "timeMs": input.time_ms,
        });
        let (mut result, frame) = self.previewer.run(&job, true).await?;
        result["issues"] = json!(issues);
        result["image"] = BASE64_STANDARD.encode(frame).into();
        about(&shown.saved, result)
    }

    /// Steps through a theme with remote keys and records what it asks for.
    async fn simulate(&self, input: Simulate) -> Result<Value> {
        if input.inputs.len() > MAX_INPUTS {
            let message = format!("A simulation takes up to {MAX_INPUTS} inputs.");
            return Err(StudioError::new("INVALID_ARGUMENTS", message));
        }
        let shown = self
            .shown(input.project_id, input.revision, &input.screen_id)
            .await?;
        let job = json!({
            "assets": self.assets, "document": shown.theme, "history": shown.history, "fixture": input.fixture, "screenId": input.screen_id,
            "inputs": input.inputs,
        });
        let (result, _) = self.previewer.run(&job, false).await?;
        about(&shown.saved, result)
    }

    /// Packs a revision that has nothing left to fix. It stays in the workspace.
    async fn export(&self, caller: &str, request: &str, input: Export) -> Result<Exported> {
        const TOOL: &str = "studio_export";
        check_id("operationId", &input.operation_id)?;
        let (id, operation) = (&input.project_id, &input.operation_id);
        let mut db = self.db.lock().await;
        let (kind, _) = project(&mut db, id).await?;
        if let Some(done) = receipt(&mut db, id, operation, TOOL, request).await? {
            return Ok(done);
        }
        let stored = load(&mut db, id, input.revision).await?;
        // Editors can go on while the samples run. A revision never changes.
        drop(db);
        let mut issues = self.issues(kind, &stored.document)?;
        if issues.is_empty() && kind == Kind::Theme {
            issues = self.try_every_sample(&stored.document).await?;
        }
        issues.truncate(MAX_ISSUES);
        if !issues.is_empty() {
            return Err(StudioError {
                issues,
                ..StudioError::new("PACKAGE_INVALID", "This revision can't be exported yet.")
            });
        }

        let mut db = self.db.lock().await;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        // The same request may have finished in the meantime.
        if let Some(done) = receipt(&mut tx, id, operation, TOOL, request).await? {
            return Ok(done);
        }
        let package = Package {
            kind,
            id: id.clone(),
            version: input.revision,
            document: stored.document,
            assets: self.assets.clone(),
            packages: self.packages.clone(),
        };
        let package_digest = tokio::task::spawn_blocking(move || package.write())
            .await
            .map_err(|error| StudioError::new("INTERNAL", error.to_string()))??;
        let exported = Exported {
            package_id: id.clone(),
            package_digest,
            issues,
            saved: Saved {
                project_id: id.clone(),
                revision: input.revision,
                digest: stored.digest,
            },
        };
        let entry = Entry {
            project: id,
            operation,
            caller,
            tool: TOOL,
            request,
            parent: None,
            revision: input.revision,
            changed_ids: &[],
        };
        record(&mut tx, entry, &exported).await?;
        tx.commit().await?;
        Ok(exported)
    }

    /// Opens each screen on each sample library, and lists those where nothing takes focus.
    async fn try_every_sample(&self, document: &Value) -> Result<Vec<Problem>> {
        let job = json!({
            "assets": self.assets, "document": document, "fixtures": theme_model::Fixture::ALL,
        });
        let (result, _) = self.previewer.run(&job, false).await?;
        let failed = result["failed"].as_array().into_iter().flatten();
        Ok(failed
            .map(|failure| {
                Problem::error(
                    failure["path"].as_str().unwrap_or_default(),
                    format!(
                        "NO_FOCUS: Nothing takes focus here with the sample {}.",
                        failure["fixture"]
                    ),
                    "Add a control that works without data, such as a button, and make it initial.",
                )
            })
            .collect())
    }

    /// A revision to show on the screen `screen`. A history appears in the built-in theme.
    async fn shown(&self, id: String, revision: u32, screen: &str) -> Result<Shown> {
        let mut db = self.db.lock().await;
        let (kind, _) = project(&mut db, &id).await?;
        let stored = load(&mut db, &id, revision).await?;
        drop(db);
        let issues = self.issues(kind, &stored.document)?;
        let (theme, history) = match kind {
            Kind::Theme => (stored.document, Value::Null),
            Kind::History => {
                let view = import::view(&stored.document);
                let history = json!({
                    "id": stored.document["id"], "workId": stored.document["workId"], "view": view
                });
                (BUILT_IN_THEME.clone(), history)
            }
        };
        let screens = theme["screens"].as_array();
        let problem = if kind == Kind::History && history["view"].is_null() {
            "This revision has no history to show yet."
        } else if !screens.is_some_and(|all| all.iter().any(|item| item["id"] == screen)) {
            "This revision has no such screen. Histories show on home, details, history and event."
        } else {
            return Ok(Shown {
                saved: Saved {
                    project_id: id,
                    revision,
                    digest: stored.digest,
                },
                theme,
                history,
                issues,
            });
        };
        Err(StudioError::new("INVALID_ARGUMENTS", problem))
    }

    async fn apply(&self, caller: &str, request: &str, input: Apply) -> Result<Applied> {
        check_id("operationId", &input.operation_id)?;
        if !(1..=MAX_CHANGES).contains(&input.changes.len()) {
            return Err(StudioError {
                issues: vec![Problem::error(
                    "/changes",
                    format!("A batch holds 1 to {MAX_CHANGES} changes."),
                    "Split the work into smaller batches.",
                )],
                ..StudioError::new("INVALID_ARGUMENTS", "The batch has the wrong size.")
            });
        }
        let mut db = self.db.lock().await;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (project_id, operation) = (&input.project_id, &input.operation_id);
        let (kind, head) = project(&mut tx, project_id).await?;
        if let Some(done) = receipt(&mut tx, project_id, operation, "studio_apply", request).await?
        {
            return Ok(done);
        }
        check_base(&mut tx, project_id, kind, input.base_revision, head).await?;
        let current = load(&mut tx, project_id, head).await?;

        let mut candidate = current.document.clone();
        for change in input.changes {
            change
                .apply(kind, &mut candidate)
                .map_err(|problem| StudioError::invalid_document(vec![problem]))?;
        }
        let candidate = normalize(candidate);
        let mut issues = kind.problems(&candidate);
        if has_errors(&issues) {
            return Err(StudioError::invalid_document(issues));
        }
        issues.truncate(MAX_ISSUES);
        let applied = Applied {
            saved: Saved {
                project_id: project_id.clone(),
                revision: next(head)?,
                digest: digest(&candidate),
            },
            changed_ids: changed_ids(&diff(kind, &current.document, &candidate)),
            issues,
        };
        let entry = Entry {
            project: project_id,
            operation,
            caller,
            tool: "studio_apply",
            request,
            parent: Some(head),
            revision: applied.saved.revision,
            changed_ids: &applied.changed_ids,
        };
        let stored = Stored {
            digest: applied.saved.digest.clone(),
            document: candidate,
            undo_to: Some(head),
            redo_to: None,
        };
        let sequence = write(&mut tx, entry, stored, &applied).await?;
        tx.commit().await?;
        self.latest.send_replace(sequence);
        Ok(applied)
    }

    async fn revert(&self, caller: &str, request: &str, input: Revert) -> Result<Saved> {
        check_id("operationId", &input.operation_id)?;
        let mut db = self.db.lock().await;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (project_id, operation) = (&input.project_id, &input.operation_id);
        let (kind, head) = project(&mut tx, project_id).await?;
        if let Some(saved) =
            receipt(&mut tx, project_id, operation, "studio_revert", request).await?
        {
            return Ok(saved);
        }
        check_base(&mut tx, project_id, kind, input.base_revision, head).await?;
        let current = load(&mut tx, project_id, head).await?;
        let (target, code, message) = match input.direction {
            Direction::Undo => (
                current.undo_to,
                "NOTHING_TO_UNDO",
                "There is nothing to undo.",
            ),
            Direction::Redo => (
                current.redo_to,
                "NOTHING_TO_REDO",
                "There is nothing to redo.",
            ),
        };
        let target = target.ok_or_else(|| StudioError::new(code, message))?;
        let mut stored = load(&mut tx, project_id, target).await?;
        // The target already knows what comes before it. Only the way back is new.
        match input.direction {
            Direction::Undo => stored.redo_to = Some(head),
            Direction::Redo => {}
        }
        let changed = changed_ids(&diff(kind, &current.document, &stored.document));
        let saved = Saved {
            project_id: project_id.clone(),
            revision: next(head)?,
            digest: stored.digest.clone(),
        };
        let entry = Entry {
            project: project_id,
            operation,
            caller,
            tool: "studio_revert",
            request,
            parent: Some(head),
            revision: saved.revision,
            changed_ids: &changed,
        };
        let sequence = write(&mut tx, entry, stored, &saved).await?;
        tx.commit().await?;
        self.latest.send_replace(sequence);
        Ok(saved)
    }
}

fn reply(result: impl Serialize) -> Result<Value> {
    let mut value = serde_json::to_value(result).map_err(corrupt)?;
    if let Some(map) = value.as_object_mut() {
        map.insert("ok".into(), true.into());
    }
    Ok(value)
}

/// A worker's result, with the revision that it is about.
fn about(saved: &Saved, mut result: Value) -> Result<Value> {
    let about = serde_json::to_value(saved).map_err(corrupt)?;
    if let (Some(result), Value::Object(about)) = (result.as_object_mut(), about) {
        result.extend(about);
    }
    reply(result)
}

fn check_range(name: &str, value: u32, range: RangeInclusive<u32>) -> Result<()> {
    if range.contains(&value) {
        return Ok(());
    }
    let message = format!("{name} goes from {} to {}.", range.start(), range.end());
    Err(StudioError::new("INVALID_ARGUMENTS", message))
}

fn parse<T: DeserializeOwned>(arguments: Value) -> Result<T> {
    serde_json::from_value(arguments).map_err(|error| StudioError {
        issues: vec![Problem::error(
            "",
            error.to_string(),
            "Match the tool's input schema.",
        )],
        ..StudioError::new("INVALID_ARGUMENTS", "The arguments do not fit this tool.")
    })
}

fn check_id(name: &str, id: &str) -> Result<()> {
    let valid = id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        return Ok(());
    }
    Err(StudioError {
        issues: vec![Problem::error(
            format!("/{name}"),
            "This is not a valid ID.",
            "Start with a lower-case letter. Then use up to 63 lower-case letters, digits or hyphens.",
        )],
        ..StudioError::new("INVALID_ARGUMENTS", format!("{name} is not a valid ID."))
    })
}

/// Refuses a write that was based on anything but the head.
async fn check_base(
    db: &mut SqliteConnection,
    project: &str,
    kind: Kind,
    base: u32,
    head: u32,
) -> Result<()> {
    if base == head {
        return Ok(());
    }
    let mut changed = Vec::new();
    if base < head {
        let from = load(db, project, base).await?;
        let to = load(db, project, head).await?;
        changed = changed_ids(&diff(kind, &from.document, &to.document));
    }
    Err(StudioError {
        current_revision: Some(head),
        changed_ids: Some(changed),
        ..StudioError::new(
            "REVISION_CONFLICT",
            "The project changed after your read. Read the current revision and compare.",
        )
    })
}

fn next(head: u32) -> Result<u32> {
    if head >= MAX_REVISION {
        return Err(StudioError::new(
            "PROJECT_FULL",
            "This project has no revision numbers left. Copy the document to a new project.",
        ));
    }
    Ok(head + 1)
}

async fn find_project(db: &mut SqliteConnection, id: &str) -> Result<Option<(Kind, u32)>> {
    let row = sqlx::query("SELECT kind, head FROM projects WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    row.map(|row| {
        let kind: String = row.try_get("kind")?;
        Ok((Kind::from_name(&kind), row.try_get("head")?))
    })
    .transpose()
}

async fn project(db: &mut SqliteConnection, id: &str) -> Result<(Kind, u32)> {
    find_project(db, id).await?.ok_or_else(|| {
        StudioError::new(
            "PROJECT_NOT_FOUND",
            format!("This workspace has no project named {id:?}."),
        )
    })
}

async fn load(db: &mut SqliteConnection, project: &str, revision: u32) -> Result<Stored> {
    let row = sqlx::query(
        "SELECT digest, document, undo_to, redo_to FROM revisions
         WHERE project_id = ? AND revision = ?",
    )
    .bind(project)
    .bind(revision)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| {
        StudioError::new(
            "REVISION_NOT_FOUND",
            format!("{project:?} has no revision {revision}."),
        )
    })?;
    Ok(Stored {
        digest: row.try_get("digest")?,
        document: stored_json(&row, "document")?,
        undo_to: row.try_get("undo_to")?,
        redo_to: row.try_get("redo_to")?,
    })
}

/// The first answer to an operation, if this is an exact retry.
async fn receipt<T: DeserializeOwned>(
    db: &mut SqliteConnection,
    project: &str,
    operation: &str,
    tool: &str,
    request: &str,
) -> Result<Option<T>> {
    let row = sqlx::query(
        "SELECT tool, request, result FROM operations WHERE project_id = ? AND operation_id = ?",
    )
    .bind(project)
    .bind(operation)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let (first_tool, first_request): (String, String) =
        (row.try_get("tool")?, row.try_get("request")?);
    if first_tool != tool || first_request != request {
        return Err(StudioError::new(
            "KEY_REUSED",
            format!("{operation:?} already named a different request. Choose a new operation ID."),
        ));
    }
    stored_json(&row, "result").map(Some)
}

/// Adds a revision, makes it the head and records why.
async fn write(
    db: &mut SqliteConnection,
    entry: Entry<'_>,
    stored: Stored,
    result: &impl Serialize,
) -> Result<i64> {
    sqlx::query("INSERT INTO revisions VALUES (?, ?, ?, ?, ?, ?)")
        .bind(entry.project)
        .bind(entry.revision)
        .bind(&stored.digest)
        .bind(stored.document.to_string())
        .bind(stored.undo_to)
        .bind(stored.redo_to)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE projects SET head = ? WHERE id = ?")
        .bind(entry.revision)
        .bind(entry.project)
        .execute(&mut *db)
        .await?;
    record(db, entry, result).await
}

async fn record(
    db: &mut SqliteConnection,
    entry: Entry<'_>,
    result: &impl Serialize,
) -> Result<i64> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| {
            i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
        });
    let done = sqlx::query(
        "INSERT INTO operations (project_id, operation_id, caller, tool, request, parent,
                                 revision, changed_ids, result, created_ms)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(entry.project)
    .bind(entry.operation)
    .bind(entry.caller)
    .bind(entry.tool)
    .bind(entry.request)
    .bind(entry.parent)
    .bind(entry.revision)
    .bind(serde_json::to_string(entry.changed_ids).map_err(corrupt)?)
    .bind(serde_json::to_string(result).map_err(corrupt)?)
    .bind(now)
    .execute(db)
    .await?;
    Ok(done.last_insert_rowid())
}

fn stored_json<T: DeserializeOwned>(row: &SqliteRow, column: &str) -> Result<T> {
    let text: String = row.try_get(column)?;
    serde_json::from_str(&text).map_err(corrupt)
}

fn corrupt(error: serde_json::Error) -> StudioError {
    eprintln!("studio-core: stored data is unreadable: {error}");
    StudioError::new(
        "STORAGE_CORRUPT",
        "The project store holds unreadable data.",
    )
}
