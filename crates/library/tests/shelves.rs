//! Scans fill the shelves, and a scan that fails takes nothing away.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use domain::{Found, Id, Pictures, Provider, WorkKind};
use library::{Filter, Library, LibraryError, Outcome, Owned, Shown};

async fn open(name: &str) -> (PathBuf, Library) {
    let root =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let library = Library::open(&root).await.unwrap();
    (root, library)
}

fn found(provider: Provider, external: &str, title: &str) -> Found {
    Found {
        kind: match provider {
            Provider::File => WorkKind::Movie,
            _ => WorkKind::Game,
        },
        provider,
        external_id: external.into(),
        title: title.into(),
        relative_path: format!("{external}/start"),
    }
}

async fn scan(library: &mut Library, root: &str, items: &[Found], complete: bool) -> Outcome {
    let mut scan = library.begin_scan(root).await.unwrap();
    let mut outcome = Outcome::Recorded { skipped: 0 };
    for part in items.chunks(1000) {
        outcome = library.record(&mut scan, part).await.unwrap();
    }
    if complete {
        library.finish_scan(scan).await.unwrap();
    }
    outcome
}

async fn shelf(library: &mut Library, filter: Filter) -> Vec<(String, bool)> {
    let page = library.browse(&filter, None, 100).await.unwrap();
    assert_eq!(page.next, None);
    page.cards
        .into_iter()
        .map(|c| (c.title, c.available))
        .collect()
}

fn titles(expected: &[(&str, bool)]) -> Vec<(String, bool)> {
    expected.iter().map(|(t, a)| ((*t).into(), *a)).collect()
}

const RECORDED: Outcome = Outcome::Recorded { skipped: 0 };

/// AC-24
#[tokio::test]
async fn a_failed_scan_takes_nothing_away() {
    let (root, mut library) = open("partial").await;
    let movies = [
        found(Provider::File, "harbor", "Harbor"),
        found(Provider::File, "pier", "Pier"),
    ];
    let games = [
        found(Provider::Steam, "2", "Lantern"),
        found(Provider::Steam, "3", "Orbit"),
    ];
    let local = [found(Provider::Gog, "1", "The Steel Sky")];
    scan(&mut library, "drive", &movies, true).await;
    scan(&mut library, "steam", &games, true).await;
    scan(&mut library, "gog", &local, true).await;
    let art = "INSERT INTO assets VALUES ('a-1', 'd', 'image/png', 1);
        INSERT INTO work_assets SELECT id, 'cover', 'a-1' FROM works";
    sqlx::raw_sql(art)
        .execute(library.database())
        .await
        .unwrap();

    // The drive goes away while it is read, and the store stops answering after one game.
    let mut late = library.begin_scan("drive").await.unwrap();
    library.root_gone("drive").await.unwrap();
    let outcome = library.record(&mut late, &movies[..1]).await.unwrap();
    assert_eq!(outcome, Outcome::Stale);
    assert_eq!(library.finish_scan(late).await.unwrap(), Outcome::Stale);
    assert_eq!(
        scan(&mut library, "steam", &games[..1], false).await,
        RECORDED
    );

    let all = library.browse(&Filter::default(), None, 100).await.unwrap();
    assert!(all.cards.iter().all(|card| card.art_id.is_some()));
    let expected = [
        ("Harbor", false),
        ("Lantern", true),
        ("Orbit", true),
        ("Pier", false),
        ("The Steel Sky", true),
    ];
    assert_eq!(
        shelf(&mut library, Filter::default()).await,
        titles(&expected)
    );

    // It comes back, and a complete scan shows that one movie was removed.
    scan(&mut library, "drive", &movies[1..], true).await;
    let only = Filter {
        kind: Some(WorkKind::Movie),
        ..Filter::default()
    };
    assert_eq!(
        shelf(&mut library, only).await,
        titles(&[("Harbor", false), ("Pier", true)])
    );
    drop(library);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_scan_keeps_corrections_and_skips_what_it_cannot_trust() {
    let (root, mut library) = open("corrections").await;
    let item = found(Provider::Gog, "1", "STEEL_SKY_v2");
    scan(&mut library, "gog", std::slice::from_ref(&item), true).await;
    let correct = "UPDATE works SET title = 'Steel Sky', sort_title = 'steel sky'";
    sqlx::raw_sql(correct)
        .execute(library.database())
        .await
        .unwrap();
    let mut outside = found(Provider::Gog, "2", "Outside");
    outside.relative_path = "../outside".into();
    let bad = [item, outside, found(Provider::Gog, "3", "  ")];
    let before = library.browse(&Filter::default(), None, 1).await.unwrap();
    assert_eq!(
        scan(&mut library, "gog", &bad, true).await,
        Outcome::Recorded { skipped: 2 }
    );
    let after = library.browse(&Filter::default(), None, 1).await.unwrap();
    // Nothing on the shelves changed, so open pages stay good.
    assert_eq!(before, after);
    assert_eq!(after.cards[0].title, "Steel Sky");
    drop(library);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn every_filter_and_page_shows_each_title_once() {
    let (root, mut library) = open("filters").await;
    let items = [
        found(Provider::Gog, "1", "The Steel Sky"),
        found(Provider::Steam, "2", "Lantern"),
        found(Provider::Steam, "4", "Lantern"),
        found(Provider::Cartridge, "3", "Orbit"),
        found(Provider::File, "harbor", "Harbor"),
    ];
    scan(&mut library, "all", &items, true).await;
    scan(&mut library, "all", &items[1..], true).await;
    let by = |providers: &[Provider]| Filter {
        providers: providers.to_vec(),
        ..Filter::default()
    };
    let steel = [("The Steel Sky", false)];
    let lanterns = [("Lantern", true), ("Lantern", true)];
    let search = |query: &str| Filter {
        query: query.into(),
        ..Filter::default()
    };
    let installed = Filter {
        kind: Some(WorkKind::Game),
        available: true,
        ..Filter::default()
    };
    for (filter, expected) in [
        (by(&[Provider::Gog]), titles(&steel)),
        (by(&[Provider::Steam]), titles(&lanterns)),
        (
            by(&[Provider::Disc, Provider::Cartridge]),
            titles(&[("Orbit", true)]),
        ),
        (
            installed,
            titles(&[lanterns[0], lanterns[1], ("Orbit", true)]),
        ),
        (search("  STEEL "), titles(&steel)),
        (search("%"), vec![]),
    ] {
        assert_eq!(
            shelf(&mut library, filter.clone()).await,
            expected,
            "{filter:?}"
        );
    }

    let all = Filter::default();
    let (mut seen, mut cursor) = (Vec::new(), None);
    loop {
        let page = library.browse(&all, cursor.as_ref(), 2).await.unwrap();
        seen.extend(page.cards.into_iter().map(|card| card.id));
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let whole = library.browse(&all, None, 100).await.unwrap();
    assert_eq!(
        seen,
        whole.cards.iter().map(|c| c.id.clone()).collect::<Vec<_>>()
    );

    let first = library.browse(&all, None, 2).await.unwrap().next;
    let other = library.browse(&search("a"), first.as_ref(), 2).await;
    assert!(matches!(other, Err(LibraryError::StalePage)));
    library.root_gone("all").await.unwrap();
    let old = library.browse(&all, first.as_ref(), 2).await;
    assert!(matches!(old, Err(LibraryError::StalePage)));
    drop(library);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn play_next_prefers_what_was_played_last() {
    let (root, mut library) = open("next").await;
    let items = [
        found(Provider::Gog, "1", "Arc"),
        found(Provider::Gog, "2", "Bay"),
        found(Provider::Gog, "3", "Cove"),
    ];
    scan(&mut library, "gog", &items, true).await;
    let page = library.browse(&Filter::default(), None, 3).await.unwrap();
    let ids: Vec<Id> = page.cards.into_iter().map(|card| card.id).collect();
    let ann = Id::try_from("ann").unwrap();
    let next = async |library: &mut Library, work: &Id| {
        library.work(work, &ann).await.unwrap().unwrap().1.next_id
    };
    assert_eq!(next(&mut library, &ids[0]).await.as_ref(), Some(&ids[1]));
    assert_eq!(next(&mut library, &ids[1]).await.as_ref(), Some(&ids[0]));
    sqlx::raw_sql(
        "INSERT INTO profiles VALUES ('ann', 'Ann');
         INSERT INTO launch_intents (id, profile_id, idempotency_key, request_digest, origin,
             work_id, state, created_ms, updated_ms)
         SELECT 'l-' || id, 'ann', id, '', 'remote', id,
             CASE title WHEN 'Bay' THEN 'failed' ELSE 'ended' END, 1, unicode(title)
         FROM works WHERE title <> 'Arc'",
    )
    .execute(library.database())
    .await
    .unwrap();
    assert_eq!(next(&mut library, &ids[0]).await.as_ref(), Some(&ids[2]));
    let recent = library.recent(&ann, 5).await.unwrap();
    assert_eq!(recent.iter().map(|c| &c.id).collect::<Vec<_>>(), [&ids[2]]);
    let (card, detail) = library.work(&ids[2], &ann).await.unwrap().unwrap();
    assert_eq!((card.title.as_str(), detail.sources.len()), ("Cove", 1));
    assert!(detail.editions[0].available);
    drop(library);
    let _ = fs::remove_dir_all(root);
}

/// NFR-4 asks for this on the media PC. Run it with `--release -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "a measurement"]
async fn pages_of_a_large_library() {
    let (root, mut library) = open("large").await;
    let items: Vec<_> = (0..100_000)
        .map(|n| {
            let provider = if n % 2 == 0 {
                Provider::Gog
            } else {
                Provider::Steam
            };
            found(
                provider,
                &n.to_string(),
                &format!("Game {}", (n * 7919) % 100_000),
            )
        })
        .collect();
    let start = Instant::now();
    scan(&mut library, "all", &items, true).await;
    println!("first scan {:?}", start.elapsed());
    let start = Instant::now();
    scan(&mut library, "all", &items, true).await;
    println!("second scan {:?}", start.elapsed());
    // Few titles are installed in the second half.
    for few in [false, true] {
        if few {
            let gone = "UPDATE installations SET available = id LIKE 'i-000%'";
            sqlx::raw_sql(gone)
                .execute(library.database())
                .await
                .unwrap();
        }
        measure(&mut library).await;
    }
    drop(library);
    let _ = fs::remove_dir_all(root);
}

async fn measure(library: &mut Library) {
    let game = Some(WorkKind::Game);
    for filter in [
        Filter::default(),
        Filter {
            kind: game,
            available: true,
            ..Filter::default()
        },
        Filter {
            providers: vec![Provider::Steam],
            ..Filter::default()
        },
        Filter {
            query: "99999".into(),
            ..Filter::default()
        },
        Filter {
            providers: vec![Provider::Disc],
            ..Filter::default()
        },
    ] {
        let (mut times, mut cursor): (Vec<Duration>, _) = (Vec::new(), None);
        for _ in 0..200 {
            let start = Instant::now();
            let page = library.browse(&filter, cursor.as_ref(), 50).await.unwrap();
            times.push(start.elapsed());
            cursor = page.next;
        }
        times.sort();
        println!("p95 {:?} {filter:?}", times[190]);
    }
}

#[tokio::test]
async fn a_hidden_title_stays_off_the_shelves_until_it_is_put_back() {
    let (root, mut library) = open("hidden").await;
    let items = [
        found(Provider::Steam, "1", "Driver"),
        found(Provider::Gog, "2", "Lantern"),
    ];
    scan(&mut library, "all", &items, true).await;
    let page = library.browse(&Filter::default(), None, 10).await.unwrap();
    let driver = page.cards[0].id.clone();
    library.hide(&driver, true).await.unwrap();
    // The next scan finds it again, and it stays hidden.
    scan(&mut library, "all", &items, true).await;
    let lantern = titles(&[("Lantern", true)]);
    assert_eq!(shelf(&mut library, Filter::default()).await, lantern);
    let hidden = Filter {
        hidden: true,
        ..Filter::default()
    };
    let expected = titles(&[("Driver", true)]);
    assert_eq!(shelf(&mut library, hidden).await, expected);
    library.hide(&driver, false).await.unwrap();
    assert_eq!(shelf(&mut library, Filter::default()).await.len(), 2);
    drop(library);
    let _ = fs::remove_dir_all(root);
}

/// The start of a PNG file, which is all that is checked.
fn png(width: u8, height: u8) -> Vec<u8> {
    let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    file.extend([0, 0, 0, width, 0, 0, 0, height, 8, 6, 0, 0, 0]);
    file
}

#[tokio::test]
async fn titles_get_the_pictures_that_are_here_already() {
    let (root, mut library) = open("pictures").await;
    let games = [
        found(Provider::Steam, "1", "Lantern"),
        found(Provider::Gog, "2", "Orbit"),
    ];
    scan(&mut library, "games", &games, true).await;
    let files = root.join("elsewhere");
    fs::create_dir_all(&files).unwrap();
    let file = |name: &str, bytes: &[u8]| {
        fs::write(files.join(name), bytes).unwrap();
        Some(files.join(name))
    };
    let shown = |provider, id: &str, cover, backdrop| Shown {
        provider,
        external_id: id.into(),
        pictures: Pictures { cover, backdrop },
    };
    let first = shown(
        Provider::Steam,
        "1",
        file("cover.png", &png(2, 3)),
        file("wide.png", &png(9, 3)),
    );
    let bad = shown(Provider::Gog, "2", file("text.png", b"no picture"), None);
    let unknown = shown(Provider::Gog, "3", file("other.png", &png(4, 4)), None);
    let all = [first.clone(), bad, unknown];
    library.show_pictures(&all).await.unwrap();

    let page = library.browse(&Filter::default(), None, 10).await.unwrap();
    let (lantern, orbit) = (&page.cards[0], &page.cards[1]);
    let cover = lantern.art_id.clone().unwrap();
    assert_eq!(orbit.art_id, None);
    let profile = library.first_profile().await.unwrap();
    let found = library.work(&lantern.id, &profile).await.unwrap().unwrap();
    assert!(found.1.backdrop_id.is_some_and(|wide| wide != cover));
    let picture = library.picture(&cover).await.unwrap();
    assert_eq!(fs::read(picture.file).unwrap(), png(2, 3));

    // The same pictures change nothing, so the TV app has nothing to read again.
    library.show_pictures(&all[..1]).await.unwrap();
    let again = library.browse(&Filter::default(), None, 10).await.unwrap();
    assert_eq!(again.generation, page.generation);

    file("cover.png", &png(3, 4));
    library.show_pictures(&[first]).await.unwrap();
    let newer = library.browse(&Filter::default(), None, 10).await.unwrap();
    assert_ne!(newer.cards[0].art_id, Some(cover));
    drop(library);
    // Windows may still have the closed library open.
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn games_of_an_account_are_on_the_shelves_before_they_are_installed() {
    let (root, mut library) = open("owned").await;
    let steel = found(Provider::Gog, "1", "Steel Sky");
    scan(&mut library, "gog", std::slice::from_ref(&steel), true).await;
    let game = |id: &str, title: &str| Owned {
        external_id: id.into(),
        title: title.into(),
    };
    let all = [
        game("1", "Steel Sky (from the store)"),
        game("2", "Tide"),
        game("3", " "),
    ];
    library.own(Provider::Gog, &all).await.unwrap();
    library
        .own(Provider::Steam, &[game("2", "Orbit")])
        .await
        .unwrap();
    let everything = titles(&[("Orbit", false), ("Steel Sky", true), ("Tide", false)]);
    assert_eq!(shelf(&mut library, Filter::default()).await, everything);
    let missing = library.without_cover().await.unwrap();
    assert_eq!(missing.len(), 3);
    assert_eq!(missing[0], (Provider::Steam, "2".into()));

    // Nothing new, so nobody has to read the shelves again.
    let before = library.browse(&Filter::default(), None, 1).await.unwrap();
    library.own(Provider::Gog, &all).await.unwrap();
    let after = library.browse(&Filter::default(), None, 1).await.unwrap();
    assert_eq!(before.generation, after.generation);

    // Somebody signs out. What is installed stays.
    library.own(Provider::Gog, &[]).await.unwrap();
    let rest = titles(&[("Orbit", false), ("Steel Sky", true)]);
    assert_eq!(shelf(&mut library, Filter::default()).await, rest);
    library.own(Provider::Gog, &all).await.unwrap();
    assert_eq!(shelf(&mut library, Filter::default()).await, everything);
    drop(library);
    fs::remove_dir_all(root).unwrap();
}
