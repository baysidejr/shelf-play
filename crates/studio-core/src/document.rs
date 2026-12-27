//! What makes two documents the same.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};
use theme_model::{Severity, validate};

use crate::Problem;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Theme,
    History,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::History => "history",
        }
    }

    pub fn from_name(name: &str) -> Self {
        if name == "theme" {
            Self::Theme
        } else {
            Self::History
        }
    }

    /// The list that holds screens or chapters, and the list inside each of those.
    pub fn lists(self) -> (&'static str, &'static str) {
        match self {
            Self::Theme => ("screens", "nodes"),
            Self::History => ("chapters", "events"),
        }
    }

    pub fn problems(self, document: &Value) -> Vec<Problem> {
        match self {
            Self::Theme => validate(document).into_iter().map(Problem::from).collect(),
            Self::History => history_model::problems(document)
                .into_iter()
                .map(Problem::from)
                .collect(),
        }
    }
}

pub fn has_errors(problems: &[Problem]) -> bool {
    problems.iter().any(|p| p.severity == Severity::Error)
}

/// Sorts keys and writes whole numbers as integers. Godot writes every number as a float, so the
/// same design would otherwise get two digests.
pub fn normalize(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(Map::from_iter(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, normalize(value))),
            ))
        }
        Value::Array(items) => Value::Array(items.into_iter().map(normalize).collect()),
        Value::Number(number) => Value::Number(whole(number)),
        other => other,
    }
}

fn whole(number: Number) -> Number {
    // Every integer up to 2^53 has an exact float.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    match number.as_f64() {
        Some(float) if number.is_f64() && float.fract() == 0.0 && float.abs() <= EXACT => {
            Number::from(float as i64)
        }
        _ => number,
    }
}

/// SHA-256 of the normalized document.
pub fn digest(normalized: &Value) -> String {
    let hash = Sha256::digest(normalized.to_string());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn key_order_and_number_style_do_not_change_the_digest() {
        let rust = json!({"a": 1, "b": [{"c": 2, "d": null}]});
        let godot = json!({"b": [{"d": null, "c": 2.0}], "a": 1.0});
        assert_eq!(digest(&normalize(rust)), digest(&normalize(godot)));
        assert_eq!(normalize(json!(1.5)), json!(1.5));
    }

    #[test]
    fn list_order_changes_the_digest() {
        assert_ne!(digest(&json!([1, 2])), digest(&json!([2, 1])));
    }
}
