//! Histories are published, revised and withdrawn while people are reading them.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use contracts::Place;
use domain::Id;
use library::{Library, LibraryError, Reading};
use packaging::{Asset, Kind};
use serde_json::{Value, json};
use sqlx::Row;

struct Home {
    root: PathBuf,
    library: Library,
}

impl Home {
    async fn new(name: &str) -> Self {
        let root =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let mut library = Library::open(&root).await.unwrap();
        // One game, bought twice.
        let setup = "INSERT INTO profiles VALUES ('ann', 'Ann'), ('ben', 'Ben');
            INSERT INTO works (id, kind, title, sort_title) VALUES ('steel-sky', 'game', 'Beneath a Steel Sky', 'steel'),
                ('lantern', 'game', 'Lantern', 'lantern'), ('harbor', 'movie', 'Harbor', 'harbor');
            INSERT INTO editions VALUES ('steel-classic', 'steel-sky', 'Classic');
            INSERT INTO sources (id, edition_id, work_id, provider, external_id) VALUES
                ('gog-steel', 'steel-classic', 'steel-sky', 'gog', '1'),
                ('steam-steel', 'steel-classic', 'steel-sky', 'steam', '2');";
        sqlx::raw_sql(setup)
            .execute(library.database())
            .await
            .unwrap();
        Self { root, library }
    }

    fn package(&self, story: &Value, picture: Option<&str>) -> PathBuf {
        let path = self.root.join("story.mchistory");
        let art: Vec<_> = picture
            .map(|file| Asset {
                name: "scan.webp".into(),
                path: root().join("fixtures/art").join(file),
            })
            .into_iter()
            .collect();
        let file = File::create(&path).unwrap();
        let id = story["id"].as_str().unwrap();
        packaging::write(Kind::History, id, 1, story, &art, file).unwrap();
        path
    }

    async fn publish(&mut self, story: &Value, expected: Option<u32>) -> Result<u32, LibraryError> {
        let package = self.package(story, None);
        let (_, revision) = self.library.publish(&package, expected).await?;
        Ok(revision)
    }

    async fn read(&mut self, profile: &str) -> Reading {
        let work = id("steel-sky");
        let found = self.library.history_of(&work, &id(profile)).await.unwrap();
        found.unwrap()
    }

    async fn open(&mut self, profile: &str, revision: u32, event: &str) {
        let history = id("steel-story");
        self.library
            .mark_read(&id(profile), &history, revision, &id(event))
            .await
            .unwrap();
    }

    async fn count(&mut self, query: &'static str) -> i64 {
        sqlx::query_scalar(query)
            .fetch_one(self.library.database())
            .await
            .unwrap()
    }

    async fn close(self) {
        drop(self.library);
        // Windows can hold the database a little longer. A new run uses another directory.
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn id(name: &str) -> Id {
    name.try_into().unwrap()
}

fn steel() -> Value {
    let file = root().join("stories/steel-story.json");
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

/// The example with these events, in this order, in one chapter.
fn with_events(names: &[&str]) -> Value {
    let mut story = steel();
    let mut event = story["chapters"][0]["events"][0].clone();
    let events = names.iter().map(|name| {
        event["id"] = (*name).into();
        event.clone()
    });
    let chapter = json!({"id": "all", "title": "All", "events": events.collect::<Vec<_>>()});
    story["chapters"] = json!([chapter]);
    story
}

fn place(event: &str, replaced: bool, read: usize) -> Option<Place> {
    Some(Place {
        event_id: id(event),
        replaced,
        read,
    })
}

/// AC-19
#[tokio::test]
async fn both_copies_of_a_game_share_one_history() {
    let mut home = Home::new("shared").await;
    assert_eq!(home.publish(&steel(), None).await.unwrap(), 1);
    let sources = sqlx::query("SELECT work_id FROM sources ORDER BY id")
        .fetch_all(home.library.database())
        .await
        .unwrap();
    assert_eq!(sources.len(), 2);
    for source in sources {
        let work = id(source.get(0));
        let ann = id("ann");
        let reading = home.library.history_of(&work, &ann).await.unwrap().unwrap();
        let events: Vec<_> = reading
            .view
            .highlights
            .iter()
            .map(|highlight| highlight.event_id.as_str())
            .collect();
        assert_eq!(
            events,
            [
                "paper-to-pixels",
                "original-release",
                "freeware",
                "gog-arrival",
                "mobile-remaster",
                "original-on-steam"
            ]
        );
        assert_eq!(reading.view.place, None);
    }
    let none = home.library.history_of(&id("lantern"), &id("ann")).await;
    assert!(none.unwrap().is_none());
    home.close().await;
}

/// AC-20
#[tokio::test]
async fn publishing_is_all_or_nothing() {
    let mut home = Home::new("publish").await;
    home.publish(&steel(), None).await.unwrap();

    let mut wrong = steel();
    wrong["chapters"][0]["events"][0]["date"] = "2003-02-29".into();
    wrong["chapters"][0]["events"][0]["precision"] = "day".into();
    match home.publish(&wrong, Some(1)).await {
        Err(LibraryError::Invalid(issues)) => {
            assert_eq!(issues[0].path, "/chapters/0/events/0/date");
        }
        other => panic!("{other:?}"),
    }
    for (work, expected) in [("nowhere", Some(1)), ("harbor", Some(1))] {
        let mut story = steel();
        story["workId"] = work.into();
        let refused = home.publish(&story, expected).await;
        assert!(matches!(refused, Err(LibraryError::NoSuchGame(_))));
    }
    let mut story = steel();
    story["workId"] = "lantern".into();
    let refused = home.publish(&story, Some(1)).await;
    assert!(matches!(refused, Err(LibraryError::AnotherGame(_))));
    story = steel();
    story["id"] = "second-story".into();
    let refused = home.publish(&story, None).await;
    assert!(matches!(refused, Err(LibraryError::HasAnother(_, _))));
    let mut story = steel();
    story["chapters"][0]["events"][0]["sources"][0] = json!({"label": "Scan", "assetId": "gone"});
    let refused = home.publish(&story, Some(1)).await;
    assert!(matches!(refused, Err(LibraryError::Package(_))));
    assert_eq!(home.read("ann").await.view.event_count, 9);

    let sixteen: Vec<_> = (0..16).map(|index| format!("event-{index}")).collect();
    let sixteen: Vec<_> = sixteen.iter().map(String::as_str).collect();
    let sixteen = with_events(&sixteen);
    let stale = home.publish(&sixteen, None).await;
    assert!(matches!(stale, Err(LibraryError::Changed(Some(1)))));
    assert_eq!(home.publish(&sixteen, Some(1)).await.unwrap(), 2);
    assert_eq!(home.read("ann").await.view.event_count, 16);
    // The same package again changes nothing.
    assert_eq!(home.publish(&sixteen, Some(2)).await.unwrap(), 2);

    let history = id("steel-story");
    home.library.select(&history, 1, Some(2)).await.unwrap();
    assert_eq!(home.read("ann").await.revision, 1);
    let missing = home.library.select(&history, 3, Some(1)).await;
    assert!(matches!(missing, Err(LibraryError::NotFound)));
    // Going back does not free a number for reuse.
    assert_eq!(
        home.publish(&with_events(&["a"]), Some(1)).await.unwrap(),
        3
    );

    let edit = sqlx::query("UPDATE history_revisions SET created_ms = 0")
        .execute(home.library.database())
        .await;
    assert!(edit.is_err(), "a revision never changes");
    let notes = "SELECT count(*) FROM outbox WHERE topic = 'history.changed'";
    assert_eq!(home.count(notes).await, 4);

    // Everything is still there after a restart.
    home.library = Library::open(&home.root).await.unwrap();
    assert_eq!(home.read("ann").await.revision, 3);
    home.close().await;
}

/// AC-23
#[tokio::test]
async fn a_profile_keeps_its_place_through_revisions() {
    let mut home = Home::new("place").await;
    home.publish(&with_events(&["a", "b", "c", "d"]), None)
        .await
        .unwrap();
    home.open("ann", 1, "a").await;
    home.open("ann", 1, "c").await;
    assert_eq!(home.read("ann").await.view.place, place("c", false, 2));
    assert_eq!(home.read("ben").await.view.place, None);

    home.publish(&with_events(&["b", "c", "a", "d"]), Some(1))
        .await
        .unwrap();
    assert_eq!(home.read("ann").await.view.place, place("c", false, 2));

    home.publish(&with_events(&["d", "a", "b"]), Some(2))
        .await
        .unwrap();
    // B came right before C last time. Ann has still only read A of what is left.
    assert_eq!(home.read("ann").await.view.place, place("b", true, 1));
    let read = "SELECT count(*) FROM history_progress";
    assert_eq!(home.count(read).await, 2);

    // Someone else's TV still shows the first revision.
    home.open("ben", 1, "c").await;
    assert_eq!(home.read("ben").await.view.place, place("b", true, 0));
    let history = id("steel-story");
    let (ben, gone) = (id("ben"), id("c"));
    let refused = home.library.mark_read(&ben, &history, 3, &gone).await;
    assert!(matches!(refused, Err(LibraryError::NotFound)));

    // Going back brings the event back, and the place with it.
    home.library.select(&history, 1, Some(3)).await.unwrap();
    assert_eq!(home.read("ann").await.view.place, place("c", false, 2));
    // Reading an event again moves the place without counting it twice.
    home.open("ann", 1, "a").await;
    assert_eq!(home.read("ann").await.view.place, place("a", false, 2));
    home.close().await;
}

#[tokio::test]
async fn pictures_are_kept_by_content() {
    let mut home = Home::new("pictures").await;
    let with_scan = |work: &str, history: &str| {
        let mut story = steel();
        story["id"] = history.into();
        story["workId"] = work.into();
        story["chapters"][0]["events"][0]["artifacts"] = json!([{
            "id": "scan", "kind": "page", "assetId": "scan", "caption": "A page",
            "alt": "A page of notes", "credit": "Ann", "rights": "Ann's own"
        }]);
        story
    };
    // Two authors call different pictures `scan`, and a third history repeats the first picture.
    for (work, history, file) in [
        ("steel-sky", "steel-story", "orbit-art.webp"),
        ("lantern", "lantern-story", "harbor-art.webp"),
    ] {
        let package = home.package(&with_scan(work, history), Some(file));
        home.library.publish(&package, None).await.unwrap();
    }
    let mut again = with_scan("steel-sky", "steel-story");
    again["title"] = "Another title".into();
    let package = home.package(&again, Some("orbit-art.webp"));
    home.library.publish(&package, Some(1)).await.unwrap();

    let mut found = Vec::new();
    for work in ["steel-sky", "lantern"] {
        let reading = home.library.history_of(&id(work), &id("ann")).await;
        let view = reading.unwrap().unwrap().view;
        let asset = &view.chapters[0].events[0].artifacts[0].asset_id;
        let digest: String = sqlx::query_scalar("SELECT digest FROM assets WHERE id = ?")
            .bind(asset.as_str())
            .fetch_one(home.library.database())
            .await
            .unwrap();
        found.push(fs::read(home.root.join("assets").join(digest)).unwrap());
    }
    let art = root().join("fixtures/art");
    assert!(found[0] == fs::read(art.join("orbit-art.webp")).unwrap());
    assert!(found[1] == fs::read(art.join("harbor-art.webp")).unwrap());
    assert_eq!(home.count("SELECT count(*) FROM assets").await, 2);
    home.close().await;
}
