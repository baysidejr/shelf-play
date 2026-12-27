//! `godot/addons/media_ui/theme_validator.gd` applies the same rules in the same order.
//! `fixtures/conformance/theme-cases.json` holds both to the same answers.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::catalog::{CATALOG, Field, FieldType};

const ID_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    pub code: Code,
    pub severity: Severity,
    /// JSON Pointer to the offending value.
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Code {
    BadReference,
    DuplicateId,
    FocusUnreachable,
    InvalidValue,
    MissingProperty,
    OutOfBounds,
    UnknownAction,
    UnknownBinding,
    UnknownComponent,
    UnknownProperty,
    UnsupportedProperty,
}

impl Code {
    pub fn name(self) -> &'static str {
        match self {
            Self::BadReference => "BAD_REFERENCE",
            Self::DuplicateId => "DUPLICATE_ID",
            Self::FocusUnreachable => "FOCUS_UNREACHABLE",
            Self::InvalidValue => "INVALID_VALUE",
            Self::MissingProperty => "MISSING_PROPERTY",
            Self::OutOfBounds => "OUT_OF_BOUNDS",
            Self::UnknownAction => "UNKNOWN_ACTION",
            Self::UnknownBinding => "UNKNOWN_BINDING",
            Self::UnknownComponent => "UNKNOWN_COMPONENT",
            Self::UnknownProperty => "UNKNOWN_PROPERTY",
            Self::UnsupportedProperty => "UNSUPPORTED_PROPERTY",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Rejects the change.
    Error,
    /// Allowed in a draft. Blocks an export.
    Warning,
}

/// Reference checks run only once the document has the right shape.
pub fn validate(document: &Value) -> Vec<Issue> {
    let mut check = Check { issues: Vec::new() };
    check.object("theme", document, "");
    if check.issues.is_empty() {
        check.references(document);
    }
    check.issues
}

struct Check {
    issues: Vec<Issue>,
}

impl Check {
    fn error(&mut self, code: Code, path: impl Into<String>) {
        self.issues.push(Issue {
            code,
            severity: Severity::Error,
            path: path.into(),
        });
    }

    fn object(&mut self, name: &str, value: &Value, path: &str) {
        let Some(map) = value.as_object() else {
            return self.error(Code::InvalidValue, path);
        };
        let fields: Vec<_> = CATALOG.fields(name).collect();
        let mut keys: Vec<_> = map.keys().collect();
        keys.sort();
        for key in keys {
            if !fields.iter().any(|(name, _)| name == key) {
                let key = key.replace('~', "~0").replace('/', "~1");
                self.error(Code::UnknownProperty, format!("{path}/{key}"));
            }
        }
        for (key, field) in &fields {
            let path = format!("{path}/{key}");
            match map.get(*key) {
                Some(value) => self.field(field, value, &path),
                None if field.required => self.error(Code::MissingProperty, path),
                None => {}
            }
        }
        if name == "node" {
            self.node_kind(&fields, map, path);
        }
    }

    fn node_kind(&mut self, fields: &[(&str, Field)], map: &Map<String, Value>, path: &str) {
        let Some(kind) = map.get("kind").filter(|k| CATALOG.allows("component", k)) else {
            return;
        };
        let kind = kind.as_str().expect("component names are strings");
        for key in CATALOG.required_by(kind) {
            if !map.contains_key(key) {
                self.error(Code::MissingProperty, format!("{path}/{key}"));
            }
        }
        for (key, field) in fields {
            let wrong_kind = !field.kinds.is_empty() && !field.kinds.iter().any(|k| k == kind);
            if map.contains_key(*key) && wrong_kind {
                self.error(Code::UnsupportedProperty, format!("{path}/{key}"));
            }
        }
    }

    fn field(&mut self, field: &Field, value: &Value, path: &str) {
        let valid = match &field.ty {
            FieldType::Const { value: expected } => value == expected,
            FieldType::Id => value.as_str().is_some_and(is_id),
            FieldType::String { min, max } => value
                .as_str()
                .is_some_and(|text| (*min..=*max).contains(&text.chars().count())),
            FieldType::Integer { min, max } => is_in(value, *min, *max),
            FieldType::Boolean => value.is_boolean(),
            FieldType::Color => value.as_str().is_some_and(is_color),
            FieldType::Rect => is_rect(value),
            FieldType::Enum { of } => {
                if !CATALOG.allows(of, value) {
                    let code = match of.as_str() {
                        "action" => Code::UnknownAction,
                        "binding" => Code::UnknownBinding,
                        "component" => Code::UnknownComponent,
                        _ => Code::InvalidValue,
                    };
                    self.error(code, path);
                }
                return;
            }
            FieldType::Object { of } => return self.object(of, value, path),
            FieldType::Array { of, min, max } => {
                let Some(items) = value.as_array() else {
                    return self.error(Code::InvalidValue, path);
                };
                if !(*min..=*max).contains(&items.len()) {
                    self.error(Code::InvalidValue, path);
                }
                for (index, item) in items.iter().enumerate() {
                    self.object(of, item, &format!("{path}/{index}"));
                }
                return;
            }
        };
        if !valid {
            self.error(Code::InvalidValue, path);
        }
    }

    fn references(&mut self, document: &Value) {
        let screens = list(document, "screens");
        self.unique(screens, "/screens");
        if !screens
            .iter()
            .any(|screen| screen["id"] == document["entry"])
        {
            self.error(Code::BadReference, "/entry");
        }
        for (index, screen) in screens.iter().enumerate() {
            self.screen(screen, &format!("/screens/{index}"));
        }
    }

    fn screen(&mut self, screen: &Value, path: &str) {
        let before = self.issues.len();
        let nodes = list(screen, "nodes");
        let focusable: Vec<_> = nodes
            .iter()
            .map(|node| CATALOG.is_focusable(node["kind"].as_str().unwrap_or_default()))
            .collect();
        let find = |id: &Value| {
            (0..nodes.len()).find(|index| focusable[*index] && nodes[*index]["id"] == *id)
        };
        self.unique(nodes, &format!("{path}/nodes"));
        let initial = find(&screen["initial"]);
        if initial.is_none() {
            self.error(Code::BadReference, format!("{path}/initial"));
        }
        let mut edges = vec![Vec::new(); nodes.len()];
        for (index, node) in nodes.iter().enumerate() {
            let path = format!("{path}/nodes/{index}");
            self.node(node, &path);
            for direction in ["left", "right", "up", "down"] {
                let Some(target) = node.get("nav").and_then(|nav| nav.get(direction)) else {
                    continue;
                };
                match find(target) {
                    Some(target) => edges[index].push(target),
                    None => self.error(Code::BadReference, format!("{path}/nav/{direction}")),
                }
            }
        }
        if self.issues.len() > before {
            return;
        }
        let mut reached = BTreeSet::new();
        let mut pending: Vec<_> = initial.into_iter().collect();
        while let Some(index) = pending.pop() {
            if reached.insert(index) {
                pending.extend(&edges[index]);
            }
        }
        for index in (0..nodes.len()).filter(|i| focusable[*i] && !reached.contains(i)) {
            self.issues.push(Issue {
                code: Code::FocusUnreachable,
                severity: Severity::Warning,
                path: format!("{path}/nodes/{index}"),
            });
        }
    }

    fn node(&mut self, node: &Value, path: &str) {
        let edge = |i: usize| node["rect"][i].as_i64().unwrap_or_default();
        let canvas = |i: usize| canvas()[i];
        if edge(0) + edge(2) > canvas(0) || edge(1) + edge(3) > canvas(1) {
            self.error(Code::OutOfBounds, format!("{path}/rect"));
        }
        for (key, field) in CATALOG.fields("node") {
            if node.get(key).is_none() {
                continue;
            }
            let bind = node.get("bind").and_then(Value::as_str).unwrap_or_default();
            let wrong_bind =
                !field.requires_bind.is_empty() && !field.requires_bind.iter().any(|b| b == bind);
            let excluded = field
                .excludes
                .is_some_and(|other| node.get(other).is_some());
            if wrong_bind || excluded {
                self.error(Code::UnsupportedProperty, format!("{path}/{key}"));
            }
        }
    }

    fn unique(&mut self, items: &[Value], path: &str) {
        let mut seen = BTreeSet::new();
        for (index, item) in items.iter().enumerate() {
            if !seen.insert(item["id"].as_str().unwrap_or_default()) {
                self.error(Code::DuplicateId, format!("{path}/{index}/id"));
            }
        }
    }
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn canvas() -> [i64; 2] {
    let size = &CATALOG.objects["theme"]["canvas"]["value"];
    [0, 1].map(|axis| size[axis].as_i64().expect("the canvas has two sizes"))
}

fn is_in(value: &Value, min: i64, max: i64) -> bool {
    value.as_i64().is_some_and(|n| (min..=max).contains(&n))
}

fn is_rect(value: &Value) -> bool {
    let [width, height] = canvas();
    let ranges = [(0, width - 1), (0, height - 1), (1, width), (1, height)];
    value.as_array().is_some_and(|rect| {
        rect.len() == ranges.len()
            && rect
                .iter()
                .zip(ranges)
                .all(|(n, (min, max))| is_in(n, min, max))
    })
}

fn is_id(text: &str) -> bool {
    text.len() <= ID_MAX
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn is_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}
