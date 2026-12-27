use std::path::PathBuf;

use contracts::{Fixture, FixtureError, Projection};
use domain::{Id, Story};
use serde_json::Value;

fn read(path: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(path)).unwrap()
}

fn id(value: &str) -> Id {
    value.try_into().unwrap()
}

fn mixed() -> Fixture {
    serde_json::from_str(&read("fixtures/mixed.fixture.json")).unwrap()
}

fn story() -> Story {
    serde_json::from_str(&read("stories/steel-story.json")).unwrap()
}

#[test]
fn mixed_shows_both_stores_and_the_documented_highlights() {
    let projection = Projection::new(&mixed(), &[story()]).unwrap();
    let steel = &projection.cards[0];
    assert_eq!(steel.id, id("steel-sky"));
    let providers = serde_json::to_value(&steel.providers).unwrap();
    assert_eq!(providers, serde_json::json!(["gog", "steam"]));

    let expected: Value = serde_json::from_str(&read("fixtures/mcp/expected.json")).unwrap();
    let history = &projection.histories[&id("steel-story")];
    let highlights: Vec<_> = history.highlights.iter().map(|h| &h.event_id).collect();
    assert_eq!(
        serde_json::to_value(highlights).unwrap(),
        expected["highlights"]
    );
    assert_eq!(history.event_count, expected["totalHistoryEvents"]);
}

#[test]
fn mixed_has_an_installed_and_a_missing_edition_of_one_game() {
    let projection = Projection::new(&mixed(), &[story()]).unwrap();
    let editions = &projection.details[&id("orbit")].editions;
    let available: Vec<_> = editions.iter().map(|e| e.available).collect();
    assert_eq!(available, [false, true]);
}

#[test]
fn play_next_is_never_the_selected_or_an_unavailable_work() {
    let mut fixture = mixed();
    for item in &mut fixture.library.installations {
        item.available = item.source_id != id("steam-orbit-anniversary");
    }
    let projection = Projection::new(&fixture, &[story()]).unwrap();
    assert_eq!(
        projection.details[&id("steel-sky")].next_id,
        Some(id("lantern"))
    );
    assert_eq!(
        projection.details[&id("lantern")].next_id,
        Some(id("steel-sky"))
    );
}

#[test]
fn a_short_play_history_is_topped_up_with_games() {
    let mut fixture = mixed();
    fixture.recent = vec![id("orbit")];
    let projection = Projection::new(&fixture, &[story()]).unwrap();
    assert_eq!(
        projection.recent,
        [id("orbit"), id("steel-sky"), id("lantern")]
    );
}

#[test]
fn an_empty_library_is_a_valid_state() {
    let fixture: Fixture = serde_json::from_str(&read("fixtures/empty.fixture.json")).unwrap();
    let projection = Projection::new(&fixture, &[]).unwrap();
    assert_eq!(projection.selection, None);
    assert!(projection.cards.is_empty() && projection.recent.is_empty());
}

#[test]
fn incomplete_fixtures_are_rejected() {
    assert_eq!(
        Projection::new(&mixed(), &[]),
        Err(FixtureError::MissingStory(id("steel-story")))
    );
    let mut fixture = mixed();
    fixture.recent.push(id("gone"));
    assert!(matches!(
        Projection::new(&fixture, &[story()]),
        Err(FixtureError::MissingWork {
            field: "recent",
            ..
        })
    ));
    let mut wrong_kind = story();
    wrong_kind.work_id = id("harbor");
    assert!(matches!(
        Projection::new(&mixed(), &[wrong_kind]),
        Err(FixtureError::UnmatchedStory(_))
    ));
}

#[test]
fn a_fixture_cannot_name_a_live_launcher() {
    let live = read("fixtures/mixed.fixture.json").replace("record-only", "steam");
    assert!(serde_json::from_str::<Fixture>(&live).is_err());
}

#[test]
fn the_story_matches_its_schema_and_survives_a_round_trip() {
    let source: Value = serde_json::from_str(&read("stories/steel-story.json")).unwrap();
    let schema: Value = serde_json::from_str(&read("schemas/history.schema.json")).unwrap();
    jsonschema::validate(&schema, &source).unwrap();
    assert_eq!(serde_json::to_value(story()).unwrap(), source);
}
