//! Checks for game histories. The JSON Schema covers shape. This adds IDs, dates and totals.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use jsonschema::Validator;
use serde_json::Value;

use crate::Problem;

const MAX_EVENTS: usize = 200;

static SCHEMA: LazyLock<Validator> = LazyLock::new(|| {
    let schema: Value = serde_json::from_str(include_str!("../../../schemas/history.schema.json"))
        .expect("the bundled history schema is JSON");
    jsonschema::validator_for(&schema).expect("the bundled history schema is valid")
});

pub fn problems(document: &Value) -> Vec<Problem> {
    let shape: Vec<_> = SCHEMA
        .iter_errors(document)
        .map(|error| {
            Problem::error(
                error.instance_path().to_string(),
                error.to_string(),
                "Match the history schema at this path.",
            )
        })
        .collect();
    if shape.is_empty() {
        references(document)
    } else {
        shape
    }
}

fn references(document: &Value) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut chapters = BTreeSet::new();
    let mut events = BTreeSet::new();
    let mut total = 0;
    for (c, chapter) in entries(document, "chapters") {
        let path = format!("/chapters/{c}");
        unique(&mut chapters, chapter, &path, &mut problems);
        for (e, event) in entries(chapter, "events") {
            total += 1;
            let path = format!("{path}/events/{e}");
            unique(&mut events, event, &path, &mut problems);
            let mut artifacts = BTreeSet::new();
            for (a, artifact) in entries(event, "artifacts") {
                let path = format!("{path}/artifacts/{a}");
                unique(&mut artifacts, artifact, &path, &mut problems);
            }
            let precision = event["precision"].as_str().unwrap_or_default();
            if !date_matches(event["date"].as_str(), precision) {
                problems.push(Problem::error(
                    format!("{path}/date"),
                    format!("INVALID_DATE: This is not a real date with the precision {precision:?}."),
                    "Use YYYY for year, YYYY-MM for month, YYYY-MM-DD for day, or null for unknown.",
                ));
            }
        }
    }
    if !(1..=MAX_EVENTS).contains(&total) {
        problems.push(Problem::error(
            "/chapters",
            format!("A history needs 1 to {MAX_EVENTS} events. This one has {total}."),
            "Add or remove events.",
        ));
    }
    problems
}

fn unique<'a>(
    seen: &mut BTreeSet<&'a str>,
    item: &'a Value,
    path: &str,
    problems: &mut Vec<Problem>,
) {
    let id = item["id"].as_str().unwrap_or_default();
    if !seen.insert(id) {
        problems.push(Problem::error(
            format!("{path}/id"),
            format!("DUPLICATE_ID: The ID {id:?} is already in use."),
            "Choose a different ID.",
        ));
    }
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
        story["chapters"][0]["events"][1]["featured"] = "yes".into();
        assert_eq!(problems(&story)[0].path, "/chapters/0/events/1/featured");
    }
}
