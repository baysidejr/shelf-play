//! Two copies of one game from different stores become one title, and can be taken apart.

use std::fs;
use std::path::{Path, PathBuf};

use domain::{Found, Id, Provider, WorkKind};
use library::{Filter, Library, LibraryError};
use sqlx::Row;

async fn open(name: &str) -> (PathBuf, Library) {
    let root =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    (root.clone(), Library::open(&root).await.unwrap())
}

async fn add(library: &mut Library, provider: Provider, id: &str, title: &str) -> Id {
    let kind = if provider == Provider::File {
        WorkKind::Movie
    } else {
        WorkKind::Game
    };
    let found = Found {
        kind,
        provider,
        external_id: id.into(),
        title: title.into(),
        relative_path: id.into(),
    };
    let mut scan = library.begin_scan(id).await.unwrap();
    library.record(&mut scan, &[found]).await.unwrap();
    let work: String = sqlx::query_scalar("SELECT work_id FROM sources WHERE external_id = ?")
        .bind(id)
        .fetch_one(library.database())
        .await
        .unwrap();
    work.try_into().unwrap()
}

/// Every row that names a title or a copy.
async fn contents(library: &mut Library) -> Vec<String> {
    let mut rows = Vec::new();
    for query in [
        "SELECT json_array(id, kind, title, sort_title, summary) FROM works",
        "SELECT json_array(id, work_id, label) FROM editions",
        "SELECT json_array(id, work_id, edition_id) FROM sources",
        "SELECT json_array(profile_id, work_id, provider, source_id) FROM preferences",
        "SELECT json_array(tag_digest, work_id, source_id) FROM nfc_mappings",
        "SELECT json_array(id, work_id, source_id) FROM launch_intents",
        "SELECT json_array(work_id, role, asset_id) FROM work_assets",
    ] {
        let found = sqlx::query(query)
            .fetch_all(library.database())
            .await
            .unwrap();
        let mut found: Vec<String> = found.iter().map(|row| row.get(0)).collect();
        found.sort();
        rows.append(&mut found);
    }
    rows
}

#[tokio::test]
async fn a_merge_moves_everything_and_can_be_undone() {
    let (root, mut library) = open("merge").await;
    let gog = add(&mut library, Provider::Gog, "1", "The Steel Sky").await;
    let steam = add(&mut library, Provider::Steam, "2", "Steel-Sky").await;
    add(&mut library, Provider::File, "3", "Steel Sky").await;
    let (first, second) = if gog < steam {
        (&gog, &steam)
    } else {
        (&steam, &gog)
    };
    assert_eq!(
        library.suggestions().await.unwrap(),
        [(first.clone(), second.clone())]
    );

    let fill = "INSERT INTO profiles VALUES ('ann', 'Ann'), ('ben', 'Ben'), ('cat', 'Cat');
        INSERT INTO assets VALUES ('a-1', 'd', 'image/png', 1);
        INSERT INTO work_assets SELECT work_id, 'cover', 'a-1' FROM sources WHERE provider = 'steam';
        INSERT INTO preferences SELECT 'ann', work_id, provider, id FROM sources WHERE provider IN ('gog', 'steam');
        INSERT INTO preferences SELECT 'ben', work_id, provider, id FROM sources WHERE provider = 'steam';
        INSERT INTO preferences SELECT 'cat', work_id, provider, NULL FROM sources WHERE provider = 'steam';
        INSERT INTO nfc_mappings SELECT 'ann', 'copy', work_id, id FROM sources WHERE provider = 'steam';
        INSERT INTO nfc_mappings SELECT 'ann', 'title', work_id, NULL FROM sources WHERE provider = 'steam';
        INSERT INTO nfc_mappings SELECT 'ann', 'own', work_id, NULL FROM sources WHERE provider = 'gog';
        INSERT INTO launch_intents (id, profile_id, idempotency_key, request_digest, origin, work_id, source_id, state, created_ms, updated_ms)
            SELECT 'l-' || provider, 'ann', id, '', 'tag', work_id, id, 'ended', 1, 1 FROM sources;
        INSERT INTO launch_intents (id, profile_id, idempotency_key, request_digest, origin, work_id, state, created_ms, updated_ms)
            SELECT 'l-none', 'ann', 'k', '', 'tag', work_id, 'failed', 1, 1 FROM sources WHERE provider = 'steam';";
    sqlx::raw_sql(fill)
        .execute(library.database())
        .await
        .unwrap();
    let before = contents(&mut library).await;

    let preview = library.preview_merge(&gog, &steam).await.unwrap();
    assert_eq!(contents(&mut library).await, before);
    let dropped: Vec<_> = preview
        .preferences
        .iter()
        .map(|p| (p.profile.as_str(), p.dropped))
        .collect();
    assert_eq!(dropped, [("ann", true), ("ben", false), ("cat", false)]);

    let journal = library.merge(&gog, &steam).await.unwrap();
    let games = Filter {
        kind: Some(WorkKind::Game),
        ..Filter::default()
    };
    let page = library.browse(&games, None, 10).await.unwrap();
    assert_eq!(page.cards.len(), 1);
    assert_eq!(page.cards[0].providers, [Provider::Gog, Provider::Steam]);
    assert_eq!(library.suggestions().await.unwrap(), []);
    // A new scan finds the same copy, not a new title.
    assert_eq!(
        add(&mut library, Provider::Steam, "2", "Steel-Sky").await,
        gog
    );

    library.undo_merge(journal).await.unwrap();
    assert_eq!(contents(&mut library).await, before);
    assert_eq!(library.suggestions().await.unwrap(), []);
    let again = library.undo_merge(journal).await;
    assert!(matches!(again, Err(LibraryError::NotFound)));
    drop(library);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn merges_that_would_lose_something_are_refused() {
    let (root, mut library) = open("refused").await;
    let gog = add(&mut library, Provider::Gog, "1", "Lantern").await;
    let steam = add(&mut library, Provider::Steam, "2", "Lantern").await;
    let other = add(&mut library, Provider::Steam, "4", "Lantern").await;
    let movie = add(&mut library, Provider::File, "3", "Lantern").await;
    assert_eq!(library.suggestions().await.unwrap().len(), 3);
    library.keep_apart(&steam, &other).await.unwrap();
    assert_eq!(library.suggestions().await.unwrap().len(), 2);
    let result = library.merge(&gog, &movie).await;
    assert!(matches!(result, Err(LibraryError::DifferentKinds)));
    assert!(matches!(
        library.merge(&gog, &gog).await,
        Err(LibraryError::NotFound)
    ));

    let history = "INSERT INTO histories (id, work_id) SELECT 'story', work_id FROM sources WHERE external_id = '2'";
    sqlx::raw_sql(history)
        .execute(library.database())
        .await
        .unwrap();
    let result = library.merge(&gog, &steam).await;
    assert!(matches!(result, Err(LibraryError::HasAnother(..))));

    let first = library.merge(&steam, &gog).await.unwrap();
    let second = library.merge(&steam, &other).await.unwrap();
    library.undo_merge(first).await.unwrap();
    library.undo_merge(second).await.unwrap();

    let inner = library.merge(&gog, &other).await.unwrap();
    library.merge(&steam, &gog).await.unwrap();
    assert!(matches!(
        library.undo_merge(inner).await,
        Err(LibraryError::LaterMerge)
    ));
    drop(library);
    let _ = fs::remove_dir_all(root);
}
