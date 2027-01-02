//! Opening, upgrading and restoring the database file.
//!
//! A verified copy is made before the first change of an upgrade. Each step is one transaction, so
//! a step that fails leaves the library as it was.

use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};

use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteJournalMode};
use sqlx::{ConnectOptions, Connection, Row};

use crate::{LibraryError, Result, now};

/// Step N turns version N - 1 into version N. Never edit a step that has been released.
const STEPS: &[&str] = &[
    include_str!("../../../schemas/library.sql"),
    include_str!("../migrations/2-state.sql"),
    include_str!("../migrations/3-scans.sql"),
    include_str!("../migrations/4-matches.sql"),
    include_str!("../migrations/5-settings.sql"),
    include_str!("../migrations/6-hidden.sql"),
    include_str!("../migrations/7-cartridges.sql"),
    include_str!("../migrations/8-facts.sql"),
    include_str!("../migrations/9-event-pictures.sql"),
    include_str!("../migrations/10-look-again.sql"),
    include_str!("../migrations/11-owned.sql"),
];

/// The version of the library that this program makes.
pub const VERSION: usize = STEPS.len();

const FILE: &str = "library.db";

/// The version of a library that nothing has open, or `None` without one.
pub async fn version_of(root: &Path) -> Result<Option<usize>> {
    if !root.join(FILE).exists() {
        return Ok(None);
    }
    let mut db = connect(&root.join(FILE)).await?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut db)
        .await?;
    db.close().await?;
    Ok(usize::try_from(version).ok())
}

/// Copies a library that nothing has open, before another version of the app may change it.
pub async fn copy_before_upgrade(root: &Path) -> Result<Option<PathBuf>> {
    let Some(version) = version_of(root).await? else {
        return Ok(None);
    };
    let mut db = connect(&root.join(FILE)).await?;
    let copy = back_up(&mut db, root, version).await;
    db.close().await?;
    copy.map(Some)
}

/// The newest copy that this version of the app can open, from before a newer one changed the library.
pub fn copy_for_this_version(root: &Path) -> Result<Option<PathBuf>> {
    let folder = match fs::read_dir(root.join("backups")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        folder => folder?,
    };
    let mut newest = None;
    for entry in folder {
        let path = entry?.path();
        let named = path.file_name().and_then(|name| name.to_str());
        let parts = named
            .and_then(|name| name.strip_prefix("library-v")?.strip_suffix(".db"))
            .and_then(|name| name.split_once('-'))
            .and_then(|(version, time)| Some((version.parse().ok()?, time.parse().ok()?)));
        let Some((version, time)) = parts else {
            continue;
        };
        let (version, time): (usize, i64) = (version, time);
        if version <= VERSION && newest.as_ref().is_none_or(|(best, _)| time > *best) {
            newest = Some((time, path));
        }
    }
    Ok(newest.map(|(_, path)| path))
}

pub(crate) async fn open(root: &Path) -> Result<SqliteConnection> {
    fs::create_dir_all(root.join("assets"))?;
    open_with(root, STEPS).await
}

async fn open_with(root: &Path, steps: &[&'static str]) -> Result<SqliteConnection> {
    let mut db = connect(&root.join(FILE)).await?;
    let version = version(&mut db, steps).await?;
    if version == steps.len() {
        return Ok(db);
    }
    if version == 0 {
        apply(&mut db, steps, 0).await?;
        return Ok(db);
    }
    let backup = back_up(&mut db, root, version).await?;
    match apply(&mut db, steps, version).await {
        Ok(()) => Ok(db),
        Err(cause) => Err(LibraryError::Upgrade {
            backup,
            cause: Box::new(cause),
        }),
    }
}

async fn connect(file: &Path) -> Result<SqliteConnection> {
    let options = SqliteConnectOptions::new()
        .filename(file)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        // Without this, INSERT OR REPLACE gets past the triggers that protect revisions.
        .pragma("recursive_triggers", "ON");
    Ok(options.connect().await?)
}

async fn version(db: &mut SqliteConnection, steps: &[&'static str]) -> Result<usize> {
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(db)
        .await?;
    usize::try_from(version)
        .ok()
        .filter(|version| *version <= steps.len())
        .ok_or(LibraryError::Newer)
}

async fn apply(db: &mut SqliteConnection, steps: &[&'static str], from: usize) -> Result<()> {
    for (index, step) in steps.iter().enumerate().skip(from) {
        if index == 0 {
            // The reference schema brings its own transaction and version.
            sqlx::raw_sql(*step).execute(&mut *db).await?;
            continue;
        }
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::raw_sql(*step).execute(&mut *tx).await?;
        check_references(&mut tx).await?;
        let version = format!("PRAGMA user_version = {}", index + 1);
        sqlx::raw_sql(sqlx::AssertSqlSafe(version))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
    }
    Ok(())
}

/// Writes a consistent copy, which gets its final name only once it has passed every check.
async fn back_up(db: &mut SqliteConnection, root: &Path, version: usize) -> Result<PathBuf> {
    let directory = root.join("backups");
    fs::create_dir_all(&directory)?;
    let unchecked = directory.join("unchecked.db");
    remove_database(&unchecked)?;
    sqlx::query("VACUUM INTO ?")
        .bind(unchecked.to_string_lossy().into_owned())
        .execute(db)
        .await?;
    OpenOptions::new()
        .write(true)
        .open(&unchecked)?
        .sync_all()?;
    let mut copy = connect(&unchecked).await?;
    let result = check(&mut copy).await;
    copy.close().await?;
    result?;
    let backup = directory.join(format!("library-v{version}-{}.db", now()));
    fs::rename(&unchecked, &backup)?;
    Ok(backup)
}

/// Replaces the library with a backup. Nothing else may have the library open. The one it replaces
/// is kept under `backups`.
pub(crate) async fn restore(root: &Path, backup: &Path) -> Result<()> {
    let staged = root.join("restoring.db");
    remove_database(&staged)?;
    let mut start = Vec::new();
    File::open(backup)?.take(16).read_to_end(&mut start)?;
    if start != b"SQLite format 3\0" {
        return Err(LibraryError::Damaged("it is not a library".into()));
    }
    fs::copy(backup, &staged)?;
    let mut db = connect(&staged).await?;
    let result = prepare(root, &mut db).await;
    // Closing the last connection moves the log into the file, and lets Windows delete it.
    db.close().await?;
    if let Err(error) = result {
        remove_database(&staged)?;
        return Err(error);
    }
    OpenOptions::new().write(true).open(&staged)?.sync_all()?;
    let current = root.join(FILE);
    let kept = root.join("backups").join(format!("replaced-{}.db", now()));
    fs::create_dir_all(root.join("backups"))?;
    if current.exists() {
        fs::copy(&current, &kept)?;
    }
    // An old log next to the new file would be applied to it.
    for suffix in ["-wal", "-shm"] {
        match fs::rename(beside(&current, suffix), beside(&kept, suffix)) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(fs::rename(&staged, &current)?)
}

async fn prepare(root: &Path, db: &mut SqliteConnection) -> Result<()> {
    let version = version(db, STEPS).await?;
    if version == 0 {
        return Err(LibraryError::Damaged("it holds no library".into()));
    }
    check(db).await?;
    check_assets(db, &root.join("assets")).await?;
    apply(db, STEPS, version).await?;
    // Whatever was installed when the backup was made has to be found again.
    let renew = "UPDATE library_state SET epoch = lower(hex(randomblob(16)));
        UPDATE installations SET available = 0;";
    sqlx::raw_sql(renew).execute(db).await?;
    Ok(())
}

async fn check(db: &mut SqliteConnection) -> Result<()> {
    let answer: String = sqlx::query_scalar("PRAGMA integrity_check(1)")
        .fetch_one(&mut *db)
        .await?;
    if answer != "ok" {
        return Err(LibraryError::Damaged(answer));
    }
    check_references(db).await
}

async fn check_references(db: &mut SqliteConnection) -> Result<()> {
    let broken = sqlx::query("PRAGMA foreign_key_check")
        .fetch_optional(db)
        .await?;
    match broken {
        Some(row) => {
            let table: String = row.try_get(0)?;
            Err(LibraryError::Damaged(format!("{table} has a broken link")))
        }
        None => Ok(()),
    }
}

async fn check_assets(db: &mut SqliteConnection, assets: &Path) -> Result<()> {
    let digests: Vec<String> = sqlx::query_scalar("SELECT digest FROM assets")
        .fetch_all(db)
        .await?;
    for digest in digests {
        let intact = match File::open(assets.join(&digest)) {
            Ok(file) => packaging::digest(BufReader::new(file))? == digest,
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if !intact {
            return Err(LibraryError::Damaged(format!(
                "the picture {digest} is missing or changed"
            )));
        }
    }
    Ok(())
}

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn remove_database(file: &Path) -> std::io::Result<()> {
    for path in [file.to_owned(), beside(file, "-wal"), beside(file, "-shm")] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remove;

    async fn count(db: &mut SqliteConnection, table: &str) -> i64 {
        let query = format!("SELECT count(*) FROM {table}");
        sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(db)
            .await
            .unwrap()
    }

    fn directory(name: &str) -> PathBuf {
        let name = format!("library-{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        remove(&root).unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        root
    }

    /// A library of version 1 with a history and a mapping.
    async fn first_version(root: &Path) {
        let mut db = open_with(root, &STEPS[..1]).await.unwrap();
        let story = r#"{"schemaVersion":1,"id":"story","workId":"game","title":"T",
            "introduction":"I","chapters":[]}"#;
        let fill = format!(
            "INSERT INTO profiles VALUES ('ann', 'Ann');
             INSERT INTO works VALUES ('game', 'game', 'Game', 'game');
             INSERT INTO histories (id, work_id) VALUES ('story', 'game');
             INSERT INTO history_revisions VALUES ('story', 'game', 1, 0, '{story}');
             UPDATE histories SET active_revision = 1;
             INSERT INTO nfc_mappings VALUES ('ann', 'digest', 'game', NULL);
             INSERT INTO outbox (topic, payload_json, created_ms) VALUES ('t', '{{}}', 0);"
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(fill))
            .execute(&mut db)
            .await
            .unwrap();
        db.close().await.unwrap();
    }

    async fn epoch(db: &mut SqliteConnection) -> String {
        sqlx::query_scalar("SELECT epoch FROM library_state")
            .fetch_one(db)
            .await
            .unwrap()
    }

    /// AC-26
    #[tokio::test]
    async fn a_failed_upgrade_changes_nothing_and_its_backup_restores() {
        let root = directory("failed-upgrade");
        first_version(&root).await;
        let faulty = [
            STEPS[0],
            "DROP TABLE nfc_mappings; CREATE TABLE early (id TEXT); INSERT INTO missing VALUES (1);",
        ];
        let error = open_with(&root, &faulty).await.unwrap_err();
        let LibraryError::Upgrade { backup, .. } = error else {
            panic!("{error}");
        };

        let mut db = open_with(&root, &STEPS[..1]).await.unwrap();
        assert_eq!(count(&mut db, "nfc_mappings").await, 1);
        // The library goes wrong in some other way, so only the backup is left.
        sqlx::raw_sql("DELETE FROM nfc_mappings")
            .execute(&mut db)
            .await
            .unwrap();
        db.close().await.unwrap();

        restore(&root, &backup).await.unwrap();
        let mut db = open(&root).await.unwrap();
        check(&mut db).await.unwrap();
        assert_eq!(count(&mut db, "nfc_mappings").await, 1);
        assert_eq!(count(&mut db, "history_revisions").await, 1);
        let first = epoch(&mut db).await;
        let copy = back_up(&mut db, &root, STEPS.len()).await.unwrap();
        db.close().await.unwrap();

        restore(&root, &copy).await.unwrap();
        let mut db = open(&root).await.unwrap();
        assert_ne!(epoch(&mut db).await, first);
        db.close().await.unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn an_upgrade_keeps_a_copy_of_the_old_version() {
        let root = directory("upgrade");
        first_version(&root).await;
        let mut db = open(&root).await.unwrap();
        assert_eq!(count(&mut db, "histories").await, 1);
        assert_eq!(version(&mut db, STEPS).await.unwrap(), STEPS.len());
        db.close().await.unwrap();
        let copies = || fs::read_dir(root.join("backups")).unwrap().count();
        assert_eq!(copies(), 1);
        open(&root).await.unwrap().close().await.unwrap();
        assert_eq!(copies(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_bad_backup_never_replaces_the_library() {
        let root = directory("bad-backup");
        first_version(&root).await;
        let mut db = open(&root).await.unwrap();
        let missing = "INSERT INTO assets VALUES ('a-1', 'gone', 'image/png', 1)";
        sqlx::raw_sql(missing).execute(&mut db).await.unwrap();
        let without_picture = back_up(&mut db, &root, STEPS.len()).await.unwrap();
        db.close().await.unwrap();
        let text = root.join("text.db");
        fs::write(
            &text,
            "This is not a database, but it is long enough to be read as one.",
        )
        .unwrap();
        let empty = root.join("empty.db");
        File::create(&empty).unwrap();
        for bad in [&without_picture, &text, &empty] {
            assert!(restore(&root, bad).await.is_err(), "{}", bad.display());
        }
        assert!(!root.join("restoring.db").exists());
        let mut db = open(&root).await.unwrap();
        assert_eq!(count(&mut db, "histories").await, 1);
        db.close().await.unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_published_revision_cannot_be_replaced() {
        let root = directory("immutable");
        first_version(&root).await;
        let mut db = open(&root).await.unwrap();
        let replace = "INSERT OR REPLACE INTO history_revisions
            SELECT history_id, work_id, revision, 5, snapshot_json FROM history_revisions";
        assert!(sqlx::raw_sql(replace).execute(&mut db).await.is_err());
        db.close().await.unwrap();
        let _ = fs::remove_dir_all(&root);
    }
}
