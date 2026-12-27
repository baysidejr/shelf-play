use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The name of the manifest inside a package. It doesn't list itself.
pub const MANIFEST: &str = "manifest.json";

const MIB: u64 = 1024 * 1024;

/// The properties whose values a runtime has to know, with the name of their list in
/// `schemas/capabilities.json`.
const CAPABILITIES: [(&str, &str); 5] = [
    ("action", "actions"),
    ("bind", "bindings"),
    ("kind", "components"),
    ("destination", "navigation"),
    ("preset", "presets"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Theme,
    History,
}

impl Kind {
    /// The name of the document inside a package.
    pub fn document(self) -> &'static str {
        match self {
            Self::Theme => "theme.json",
            Self::History => "history.json",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Theme => "mctheme",
            Self::History => "mchistory",
        }
    }

    /// Everything a package holds, the manifest included.
    pub fn max_files(self) -> usize {
        match self {
            Self::Theme => 256,
            Self::History => 2500,
        }
    }

    pub fn max_file_bytes(self) -> u64 {
        match self {
            Self::Theme => 64 * MIB,
            Self::History => 1024 * MIB,
        }
    }

    /// Leaves room for the manifest and for the ZIP file's own records.
    pub fn max_package_bytes(self) -> u64 {
        self.max_total_bytes() + MIB + self.max_files() as u64 * 1024
    }

    pub fn max_total_bytes(self) -> u64 {
        match self {
            Self::Theme => 64 * MIB,
            Self::History => 2048 * MIB,
        }
    }
}

/// What a package holds and needs. It has no times or places, so equal content gives an equal
/// manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub kind: Kind,
    /// The Studio project. Later versions of the same work keep it.
    pub package_id: String,
    /// The project's revision, so a newer export always has a higher version.
    pub package_version: u32,
    /// The format of the document.
    pub schema_version: u32,
    /// The program that made the package.
    pub exporter: String,
    /// The oldest player that can use the package.
    pub min_runtime: String,
    /// Sorted, such as `actions.open_history`.
    pub required_capabilities: Vec<String>,
    /// The path of the document.
    pub document: String,
    /// Sorted by path.
    pub files: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// Everything in the catalog that a theme uses.
pub(crate) fn required_capabilities(kind: Kind, document: &Value) -> Vec<String> {
    let mut found = BTreeSet::new();
    // A history also has properties named `kind`, but it only needs its own format.
    if kind == Kind::Theme {
        collect(document, &mut found);
    }
    found.into_iter().collect()
}

fn collect(value: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let list = CAPABILITIES.iter().find(|(property, _)| property == key);
                match (list, value.as_str()) {
                    (Some((_, list)), Some(name)) => {
                        found.insert(format!("{list}.{name}"));
                    }
                    _ => collect(value, found),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect(item, found)),
        _ => {}
    }
}
