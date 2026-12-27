//! Compares two revisions by ID, so a moved or reordered item is not reported as new.
//!
//! A path is a list of IDs, then the property after an `@`, which no ID can contain:
//! `home/play/@rect`, `home/@initial`, `@style/accent`. `@order` lists IDs whose order changed.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::document::Kind;

/// `null` stands for something that is not there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Difference {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

pub fn diff(kind: Kind, before: &Value, after: &Value) -> Vec<Difference> {
    let (outer, inner) = kind.lists();
    let mut found = Vec::new();
    properties(before, after, "", outer, &mut found);
    items(
        before,
        after,
        outer,
        "",
        &mut found,
        &mut |a, b, path, found| {
            properties(a, b, path, inner, found);
            items(a, b, inner, path, found, &mut |a, b, path, found| {
                properties(a, b, path, "", found);
            });
        },
    );
    found
}

/// The screens, controls, chapters, events or document settings that a diff touches.
pub fn changed_ids(changes: &[Difference]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut ids = Vec::new();
    for change in changes {
        let id = match change.path.split_once("/@") {
            Some((item, _)) => item,
            None if change.path.starts_with('@') => change.path.split('/').next().unwrap_or(""),
            None => &change.path,
        };
        if seen.insert(id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

type Compare<'a> = &'a mut dyn FnMut(&Value, &Value, &str, &mut Vec<Difference>);

fn items(
    before: &Value,
    after: &Value,
    name: &str,
    parent: &str,
    found: &mut Vec<Difference>,
    compare: Compare,
) {
    let (old, new) = (list(before, name), list(after, name));
    let find = |items: &[Value], id: &str| items.iter().find(|item| id_of(item) == id).cloned();
    for item in new {
        let path = format!("{parent}{}", id_of(item));
        match find(old, id_of(item)) {
            Some(previous) => compare(&previous, item, &format!("{path}/"), found),
            None => push(found, path, Value::Null, item.clone()),
        }
    }
    for item in old {
        if find(new, id_of(item)).is_none() {
            push(
                found,
                format!("{parent}{}", id_of(item)),
                item.clone(),
                Value::Null,
            );
        }
    }
    let shared = |items: &[Value], other: &[Value]| -> Vec<Value> {
        items
            .iter()
            .filter(|item| find(other, id_of(item)).is_some())
            .map(|item| id_of(item).into())
            .collect()
    };
    let (was, is) = (shared(old, new), shared(new, old));
    if was != is {
        push(found, format!("{parent}@order"), was.into(), is.into());
    }
}

fn properties(
    before: &Value,
    after: &Value,
    parent: &str,
    skip: &str,
    found: &mut Vec<Difference>,
) {
    let none = Map::new();
    let (old, new) = (
        before.as_object().unwrap_or(&none),
        after.as_object().unwrap_or(&none),
    );
    let keys: BTreeSet<_> = old.keys().chain(new.keys()).collect();
    for key in keys.into_iter().filter(|key| *key != skip) {
        let (a, b) = (old.get(key), new.get(key));
        if a == b {
            continue;
        }
        let path = format!("{parent}@{key}");
        // Only document settings such as `style` are groups worth splitting.
        if let (true, Some(Value::Object(a)), Some(Value::Object(b))) = (parent.is_empty(), a, b) {
            let names: BTreeSet<_> = a.keys().chain(b.keys()).collect();
            for name in names
                .into_iter()
                .filter(|name| a.get(*name) != b.get(*name))
            {
                push(
                    found,
                    format!("{path}/{name}"),
                    or_null(a.get(name)),
                    or_null(b.get(name)),
                );
            }
        } else {
            push(found, path, or_null(a), or_null(b));
        }
    }
}

fn push(found: &mut Vec<Difference>, path: String, before: Value, after: Value) {
    found.push(Difference {
        path,
        before,
        after,
    });
}

fn or_null(value: Option<&Value>) -> Value {
    value.cloned().unwrap_or(Value::Null)
}

fn list<'a>(parent: &'a Value, name: &str) -> &'a [Value] {
    parent
        .get(name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn id_of(item: &Value) -> &str {
    item.get("id").and_then(Value::as_str).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn names_what_changed_by_id() {
        let before = json!({
            "title": "One", "style": {"accent": "#111111", "radius": 4},
            "screens": [
                {"id": "home", "initial": "a", "nodes": [{"id": "a", "rect": [0]}, {"id": "b"}, {"id": "c"}]},
                {"id": "old", "nodes": []}
            ]
        });
        let after = json!({
            "title": "One", "style": {"accent": "#222222", "radius": 4},
            "screens": [
                {"id": "home", "initial": "b", "nodes": [{"id": "b"}, {"id": "a", "rect": [1]}, {"id": "d"}]}
            ]
        });
        let changes = diff(Kind::Theme, &before, &after);
        let paths: Vec<_> = changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "@style/accent",
                "home/@initial",
                "home/a/@rect",
                "home/d",
                "home/c",
                "home/@order",
                "old"
            ]
        );
        assert_eq!(changes[5].before, json!(["a", "b"]));
        assert_eq!(changes[4].after, Value::Null);
        assert_eq!(
            changed_ids(&changes),
            ["@style", "home", "home/a", "home/d", "home/c", "old"]
        );
        assert!(diff(Kind::Theme, &after, &after).is_empty());
    }
}
