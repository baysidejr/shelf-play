//! Reads a history that a person wrote or received as a file. `serde_json` would silently keep the
//! last of two equal keys, so this says where the second one is.

use std::cell::RefCell;
use std::fmt;

use contracts::HistoryView;
use domain::Story;
use serde::Serialize;
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use crate::Problem;
use crate::document::{Kind, has_errors, normalize};

/// What an import found. Nothing was saved.
#[derive(Serialize)]
pub struct Checked {
    /// `null` when the text is not JSON.
    pub document: Value,
    /// What the TV shows, once there is nothing left to fix.
    pub history: Option<HistoryView>,
    pub issues: Vec<Problem>,
}

pub fn check(text: &str) -> Checked {
    let document = match read(text) {
        Ok(document) => normalize(document),
        Err(problem) => {
            return Checked {
                document: Value::Null,
                history: None,
                issues: vec![problem],
            };
        }
    };
    let issues = Kind::History.problems(&document);
    Checked {
        history: if has_errors(&issues) {
            None
        } else {
            view(&document)
        },
        document,
        issues,
    }
}

/// Only a valid history has one.
pub fn view(document: &Value) -> Option<HistoryView> {
    let story: Story = serde_json::from_value(document.clone()).ok()?;
    Some(HistoryView::new(&story))
}

fn read(text: &str) -> Result<Value, Problem> {
    // Some editors start a file with this mark.
    let text = text.trim_start_matches('\u{feff}');
    let path = RefCell::default();
    let mut source = serde_json::Deserializer::from_str(text);
    let result = Strict { path: &path }
        .deserialize(&mut source)
        .and_then(|value| source.end().map(|()| value));
    result.map_err(|error| {
        let path: String = path.borrow().iter().map(|key| format!("/{key}")).collect();
        // The message ends with the line and column.
        Problem::error(
            path,
            format!("INVALID_JSON: {error}."),
            "Correct the text there.",
        )
    })
}

/// Builds a value, and leaves the path in place when something is wrong.
#[derive(Clone, Copy)]
struct Strict<'a> {
    path: &'a RefCell<Vec<String>>,
}

impl<'de> DeserializeSeed<'de> for Strict<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, source: D) -> Result<Value, D::Error> {
        source.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Strict<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Number::from_f64(value).map_or(Value::Null, Value::Number))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(value.into())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let mut found = Vec::new();
        self.path.borrow_mut().push("0".into());
        while let Some(item) = items.next_element_seed(self)? {
            found.push(item);
            if let Some(index) = self.path.borrow_mut().last_mut() {
                *index = found.len().to_string();
            }
        }
        self.path.borrow_mut().pop();
        Ok(found.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        let mut found = Map::new();
        while let Some(key) = entries.next_key::<String>()? {
            self.path.borrow_mut().push(key.clone());
            if found.contains_key(&key) {
                return Err(A::Error::custom(format!("the key {key:?} is here twice")));
            }
            let value = entries.next_value_seed(self)?;
            found.insert(key, value);
            self.path.borrow_mut().pop();
        }
        Ok(found.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORY: &str = include_str!("../../../stories/steel-story.json");

    #[test]
    fn a_good_file_becomes_a_document() {
        let checked = check(&format!("\u{feff}{STORY}"));
        assert_eq!(checked.issues, []);
        assert_eq!(checked.history.unwrap().event_count, 9);
        assert_eq!(checked.document["id"], "steel-story");
    }

    #[test]
    fn says_where_the_text_is_wrong() {
        let twice = STORY.replacen("\"precision\"", "\"title\": \"Again\", \"precision\"", 1);
        for (text, path, message) in [
            (
                twice.as_str(),
                "/chapters/0/events/0/title",
                "twice at line",
            ),
            (&STORY[..STORY.len() / 2], "/chapters/", "at line"),
            (&format!("{STORY} more"), "", "trailing characters at line"),
            ("", "", "at line 1"),
        ] {
            let checked = check(text);
            assert_eq!(checked.document, Value::Null);
            let problem = &checked.issues[0];
            assert!(problem.path.starts_with(path), "{problem:?}");
            assert!(problem.message.contains(message), "{problem:?}");
        }
        assert!(!check("{\"title\": 5}").issues.is_empty());
    }
}
