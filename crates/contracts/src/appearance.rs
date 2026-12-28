use std::collections::BTreeSet;

use domain::Id;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Fixed,
    Startup,
    Daily,
    Weekly,
}

/// How a profile's theme is chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Appearance {
    pub mode: ThemeMode,
    /// The theme for `fixed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme_id: Option<Id>,
    /// The themes that the other modes choose from.
    pub pool: BTreeSet<Id>,
    pub avoid_repeat: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppearanceView {
    /// `None` shows the built-in theme.
    pub appearance: Option<Appearance>,
    /// What can be chosen now, in the order to show it in.
    pub themes: Vec<ThemeChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThemeChoice {
    pub id: Id,
    pub title: String,
}

/// The theme to show. Its folder is on this computer. A theme that comes with the TV app has none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShownTheme {
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

/// A package that waits for the owner's approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaitingPackage {
    pub digest: String,
    pub kind: String,
    pub file: String,
}

/// `expected_revision` is the revision of the history that the owner agreed to replace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActivatePackage {
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u32>,
}
