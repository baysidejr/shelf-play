use domain::{Id, Provider};
use serde::{Deserialize, Serialize};

/// Where the TV app returns to after a game, by meaning and not by position on the screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Anchor {
    pub route: String,
    pub work_id: Id,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchRequest {
    pub work_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition_id: Option<Id>,
    /// The copy that somebody chose. Wins over the edition, which may have no copy that works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_to: Option<Anchor>,
    /// The launch that somebody was told about, and agreed to leave behind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaunchState {
    /// Chosen and written down. Nothing has started.
    Reserved,
    /// Being started. After a crash here, nobody knows whether it did.
    Dispatching,
    /// Another program took over. It may not say when the game ends.
    HandedOff,
    Running,
    Ended,
    Failed,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchReceipt {
    pub id: Id,
    pub state: LaunchState,
    pub work_id: Id,
    pub source_id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub return_to: Option<Anchor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

/// One copy to choose from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choice {
    pub source_id: Id,
    pub edition_id: Id,
    pub provider: Provider,
    pub label: String,
    pub available: bool,
}
