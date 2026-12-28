use std::path::PathBuf;

use serde_json::Value;
use theme_model::{Code, Issue, Theme, ThemeError, validate};

fn read(path: &str) -> Value {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    serde_json::from_str(&std::fs::read_to_string(root.join(path)).unwrap()).unwrap()
}

fn apply(document: &mut Value, edit: &Value) {
    let (parent, key) = edit["path"].as_str().unwrap().rsplit_once('/').unwrap();
    let key = key.replace("~1", "/").replace("~0", "~");
    let parent = document
        .pointer_mut(parent)
        .unwrap()
        .as_object_mut()
        .unwrap();
    match edit["op"].as_str().unwrap() {
        "set" => {
            parent.insert(key, edit["value"].clone());
        }
        "remove" => {
            parent.remove(&key).unwrap();
        }
        other => panic!("unknown edit {other}"),
    }
}

fn cases() -> Vec<(String, Value, Vec<Issue>)> {
    let file = read("fixtures/conformance/theme-cases.json");
    let base = read(file["base"].as_str().unwrap());
    let cases = file["cases"].as_array().unwrap();
    cases
        .iter()
        .map(|case| {
            let mut document = base.clone();
            for edit in case["edits"].as_array().unwrap() {
                apply(&mut document, edit);
            }
            let issues = serde_json::from_value(case["issues"].clone()).unwrap();
            (case["name"].as_str().unwrap().into(), document, issues)
        })
        .collect()
}

#[test]
fn every_case_reports_the_expected_issues() {
    for (name, document, expected) in cases() {
        assert_eq!(validate(&document), expected, "{name}");
    }
}

/// Clients see the JSON Schema, so it must not promise something the validator refuses.
#[test]
fn the_json_schema_agrees_on_document_shape() {
    let schema = jsonschema::validator_for(&read("schemas/theme.schema.json")).unwrap();
    for (name, document, issues) in cases() {
        // These rules compare parts of a document, which the schema cannot express.
        let shape = |issue: &&Issue| match issue.code {
            Code::BadReference | Code::DuplicateId | Code::FocusUnreachable | Code::OutOfBounds => {
                false
            }
            Code::UnsupportedProperty => {
                name != "filter header on recent items" && name != "fixed and bound image"
            }
            _ => true,
        };
        let has_shape_issue = issues.iter().any(|issue| shape(&issue));
        assert_eq!(schema.is_valid(&document), !has_shape_issue, "{name}");
    }
}

#[test]
fn both_themes_are_clean_and_survive_a_round_trip() {
    for path in [
        "themes/stadia.theme.json",
        "themes/column.theme.json",
        "themes/xbox-series-style.theme.json",
        "themes/switch-style.theme.json",
        "themes/big-picture-style.theme.json",
    ] {
        let source = read(path);
        assert_eq!(validate(&source), [], "{path}");
        let theme = Theme::parse(&source.to_string()).unwrap();
        assert_eq!(serde_json::to_value(&theme).unwrap(), source, "{path}");
    }
}

#[test]
fn parsing_accepts_draft_warnings_and_refuses_errors() {
    for (name, document, issues) in cases() {
        let only_warnings = issues.iter().all(|i| i.code == Code::FocusUnreachable);
        match Theme::parse(&document.to_string()) {
            Ok(_) => assert!(only_warnings, "{name}"),
            Err(ThemeError::Invalid(found)) => assert_eq!(found, issues, "{name}"),
            Err(other) => panic!("{name}: {other}"),
        }
    }
}
