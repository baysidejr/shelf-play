//! Checks for game histories. The JSON Schema covers shape. This adds IDs, dates and totals.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use jsonschema::error::ValidationErrorKind;
use jsonschema::{ValidationError, Validator};
use serde_json::Value;

const MAX_EVENTS: usize = 200;

/// One thing to fix. A history with any cannot be saved or published.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// JSON Pointer to the offending value.
    pub path: String,
    pub message: String,
    pub repair: &'static str,
}

impl Issue {
    fn new(path: impl Into<String>, message: impl Into<String>, repair: &'static str) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
            repair,
        }
    }
}

static SCHEMA: LazyLock<Validator> = LazyLock::new(|| {
    let schema: Value = serde_json::from_str(include_str!("../../../schemas/history.schema.json"))
        .expect("the bundled history schema is JSON");
    jsonschema::validator_for(&schema).expect("the bundled history schema is valid")
});

pub fn problems(document: &Value) -> Vec<Issue> {
    let mut found = Vec::new();
    for error in SCHEMA.iter_errors(document) {
        shape(document, &error, &mut found);
    }
    for problem in references(document) {
        // The schema may have said the same about this value.
        if !found.iter().any(|other| other.path == problem.path) {
            found.push(problem);
        }
    }
    found
}

fn shape(document: &Value, error: &ValidationError, found: &mut Vec<Issue>) {
    let path = error.instance_path().to_string();
    match error.kind() {
        // A source is a link or a file. Name the wrong field in the one that was meant.
        ValidationErrorKind::OneOfNotValid { context } if context.len() == 2 => {
            let source = document.pointer(&path);
            let is_file = source.is_some_and(|source| source.get("assetId").is_some());
            for inner in &context[usize::from(is_file)] {
                shape(document, inner, found);
            }
        }
        ValidationErrorKind::MaxItems { .. } if path.ends_with("/events") => {
            found.push(too_many(format!("{path}/{MAX_EVENTS}")));
        }
        _ => found.push(Issue::new(
            path,
            error.to_string(),
            "Match the history schema at this path.",
        )),
    }
}

fn too_many(path: String) -> Issue {
    Issue::new(
        path,
        format!("TOO_MANY_EVENTS: A history holds up to {MAX_EVENTS} events."),
        "Remove this event and the ones after it, or combine some.",
    )
}

fn references(document: &Value) -> Vec<Issue> {
    let mut problems = Vec::new();
    let mut chapters = BTreeMap::new();
    let mut events = BTreeMap::new();
    let mut total = 0;
    find_markup(document, "", &mut problems);
    for (c, chapter) in entries(document, "chapters") {
        let path = format!("/chapters/{c}");
        unique(&mut chapters, chapter, &path, &mut problems);
        for (e, event) in entries(chapter, "events") {
            total += 1;
            let path = format!("{path}/events/{e}");
            unique(&mut events, event, &path, &mut problems);
            if total == MAX_EVENTS + 1 {
                problems.push(too_many(path.clone()));
            }
            let mut artifacts = BTreeMap::new();
            for (a, artifact) in entries(event, "artifacts") {
                let path = format!("{path}/artifacts/{a}");
                unique(&mut artifacts, artifact, &path, &mut problems);
            }
            let precision = event["precision"].as_str().unwrap_or_default();
            let known = matches!(precision, "unknown" | "year" | "month" | "day");
            if known && !date_matches(event["date"].as_str(), precision) {
                problems.push(Issue::new(
                    format!("{path}/date"),
                    format!("INVALID_DATE: This is not a real date with the precision {precision:?}."),
                    "Use YYYY for year, YYYY-MM for month, YYYY-MM-DD for day, or null for unknown.",
                ));
            }
        }
    }
    problems
}

fn unique<'a>(
    seen: &mut BTreeMap<&'a str, String>,
    item: &'a Value,
    path: &str,
    problems: &mut Vec<Issue>,
) {
    let Some(id) = item["id"].as_str() else {
        return;
    };
    if let Some(first) = seen.get(id) {
        problems.push(Issue::new(
            format!("{path}/id"),
            format!("DUPLICATE_ID: The ID {id:?} is already in use at {first}."),
            "Choose a different ID.",
        ));
    } else {
        seen.insert(id, format!("{path}/id"));
    }
}

/// The TV shows plain text, so a tag is always a mistake.
fn find_markup(value: &Value, path: &str, problems: &mut Vec<Issue>) {
    match value {
        Value::String(text) if has_markup(text) => problems.push(Issue::new(
            path,
            "RAW_HTML: This text holds an HTML tag.",
            "Write plain text. Links belong in sources.",
        )),
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                find_markup(item, &format!("{path}/{index}"), problems);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                find_markup(item, &format!("{path}/{key}"), problems);
            }
        }
        _ => {}
    }
}

/// A `<` with a name, `/` or `!` right after it, and a `>` later on. Finds no fault with `<3`.
fn has_markup(text: &str) -> bool {
    text.match_indices('<').any(|(at, _)| {
        let rest = &text[at + 1..];
        rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!')
            && rest.contains('>')
    })
}

fn entries<'a>(parent: &'a Value, name: &str) -> impl Iterator<Item = (usize, &'a Value)> {
    parent[name].as_array().into_iter().flatten().enumerate()
}

fn date_matches(date: Option<&str>, precision: &str) -> bool {
    let Some(date) = date else {
        return precision == "unknown";
    };
    let widths: &[usize] = match precision {
        "year" => &[4],
        "month" => &[4, 2],
        "day" => &[4, 2, 2],
        _ => return false,
    };
    let parts: Vec<_> = date.split('-').collect();
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if parts.len() != widths.len()
        || !parts
            .iter()
            .zip(widths)
            .all(|(part, width)| part.len() == *width && digits(part))
    {
        return false;
    }
    let number = |index: usize| parts.get(index).map_or(1, |part| part.parse().unwrap_or(0));
    let (year, month, day): (u32, u32, u32) = (number(0), number(1), number(2));
    let leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return false,
    };
    (1..=last).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_must_exist_and_match_their_precision() {
        for (date, precision) in [
            (None, "unknown"),
            (Some("1994"), "year"),
            (Some("1993-10"), "month"),
            (Some("2024-02-29"), "day"),
            (Some("2000-02-29"), "day"),
        ] {
            assert!(date_matches(date, precision), "{date:?} {precision}");
        }
        for (date, precision) in [
            (None, "year"),
            (Some("1994"), "unknown"),
            (Some("1994"), "day"),
            (Some("1994-13"), "month"),
            (Some("2023-02-29"), "day"),
            (Some("1900-02-29"), "day"),
            (Some("2020-04-31"), "day"),
            (Some("2020-4-01"), "day"),
            (Some("+020"), "year"),
        ] {
            assert!(!date_matches(date, precision), "{date:?} {precision}");
        }
    }

    #[test]
    fn names_the_exact_field() {
        let source = include_str!("../../../stories/steel-story.json");
        let mut story: Value = serde_json::from_str(source).unwrap();
        assert_eq!(problems(&story), []);
        story["chapters"][1]["id"] = story["chapters"][0]["id"].clone();
        story["chapters"][1]["events"][0]["date"] = "2003-02-29".into();
        let paths: Vec<_> = problems(&story).into_iter().map(|p| p.path).collect();
        assert_eq!(paths, ["/chapters/1/id", "/chapters/1/events/0/date"]);
        let message = &problems(&story)[0].message;
        assert!(message.contains("at /chapters/0/id"), "{message}");

        let mut story: Value = serde_json::from_str(source).unwrap();
        let events = &mut story["chapters"][0]["events"];
        events[0]["summary"] = "I <3 games, and 2 < 3 > 1.".into();
        events[1]["summary"] = "<b>Bold</b>".into();
        assert_eq!(problems(&story).len(), 1);
        assert_eq!(problems(&story)[0].path, "/chapters/0/events/1/summary");

        let mut story: Value = serde_json::from_str(source).unwrap();
        let event = story["chapters"][0]["events"][0].clone();
        story["chapters"][3]["events"] = (0..200)
            .map(|index| {
                let mut event = event.clone();
                event["id"] = format!("event-{index}").into();
                event
            })
            .collect();
        let excess = problems(&story);
        assert_eq!(excess.len(), 1);
        // Seven events come before this chapter.
        assert_eq!(excess[0].path, "/chapters/3/events/193");

        let mut story: Value = serde_json::from_str(source).unwrap();
        let events = &mut story["chapters"][0]["events"];
        events[0]["sources"][0]["url"] = "javascript:alert(1)".into();
        events[1]["featured"] = "yes".into();
        events[1]["sources"][0] = serde_json::json!({"label": "Scan", "assetId": "No File"});
        events[2]["date"] = "1995-02-30".into();
        events[2]["precision"] = "day".into();
        events[2]["artifacts"] = serde_json::json!([{
            "id": "clip", "kind": "video", "assetId": "clip", "caption": "A clip",
            "credit": "Me", "rights": "Mine",
        }]);
        let mut paths: Vec<_> = problems(&story).into_iter().map(|p| p.path).collect();
        paths.sort();
        paths.dedup();
        assert_eq!(
            paths,
            [
                "/chapters/0/events/0/sources/0/url",
                "/chapters/0/events/1/featured",
                "/chapters/0/events/1/sources/0/assetId",
                "/chapters/0/events/2/artifacts/0",
                "/chapters/0/events/2/date",
            ]
        );
    }
}
