use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection, Executor};

const SCHEMA: &str = include_str!("../../../schemas/library.sql");
const STORY: &str = include_str!("../../../stories/steel-story.json");

const SAMPLE: &str = "
    INSERT INTO profiles VALUES ('family','Family');
    INSERT INTO works VALUES ('steel-sky','game','Beneath a Steel Sky','beneath a steel sky');
    INSERT INTO works VALUES ('film','movie','Sample','sample');
    INSERT INTO editions VALUES ('classic','steel-sky','Classic');
    INSERT INTO sources VALUES ('gog-steel','classic','steel-sky','gog','fixture-gog');
    INSERT INTO sources VALUES ('steam-steel','classic','steel-sky','steam','fixture-steam');
    INSERT INTO histories(id,work_id) VALUES ('steel-story','steel-sky');
";

async fn library(path: &std::path::Path) -> SqliteConnection {
    let mut db = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .connect()
        .await
        .unwrap();
    db.execute(SCHEMA).await.unwrap();
    db.execute(SAMPLE).await.unwrap();
    sqlx::query("INSERT INTO history_revisions VALUES ('steel-story','steel-sky',1,0,?)")
        .bind(STORY)
        .execute(&mut db)
        .await
        .unwrap();
    db.execute("UPDATE histories SET active_revision=1")
        .await
        .unwrap();
    db
}

#[tokio::test]
async fn the_bundled_sqlite_enforces_the_reference_schema() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = directory.join(format!("library-{}.db", std::process::id()));
    let mut db = library(&path).await;

    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(mode, "wal");

    for rejected in [
        "UPDATE history_revisions SET created_ms=1",
        "DELETE FROM history_revisions",
        "UPDATE histories SET active_revision=99",
        "INSERT INTO histories(id,work_id) VALUES('other','steel-sky')",
        "INSERT INTO histories(id,work_id) VALUES('film-story','film')",
        "INSERT INTO preferences VALUES ('family','film','gog','gog-steel')",
        "INSERT INTO nfc_mappings VALUES ('family','digest','film','steam-steel')",
        "INSERT INTO installations VALUES ('bad','steam-steel','root',NULL,'../invalid',1)",
    ] {
        let error = db.execute(rejected).await.unwrap_err();
        let error = error.into_database_error().expect(rejected);
        assert!(error.message().contains("constraint") || error.message().contains("immutable"));
    }

    let state: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(state, "ok");
    db.close().await.unwrap();
    std::fs::remove_file(path).unwrap();
}
