use domain::Id;
use serde::{Deserialize, Serialize};

use crate::{Anchor, Choice, HistoryView, LaunchReceipt, WorkCard, WorkDetail};

/// Clients and the service have to agree on this number.
pub const API_VERSION: u32 = 1;

/// Shows that a program may read the endpoint file.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    pub secret: String,
    pub version: u32,
}

/// What the Home command did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeResult {
    /// The open TV app was asked to come to the front.
    Shown,
    Started,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub id: Id,
    pub name: String,
}

/// Sequence numbers are text, because JSON readers such as Godot's lose the end of large numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    pub profile: Profile,
    pub epoch: String,
    pub generation: String,
    pub seq: String,
    /// Where the game that is being played was started from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_to: Option<Anchor>,
}

/// Says what to read again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    pub seq: String,
    pub topic: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revision: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Changes {
    /// Ask again after `seq`, which can be past the last event listed.
    Events {
        seq: String,
        events: Vec<Change>,
    },
    ResyncRequired,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkPage {
    pub cards: Vec<WorkCard>,
    pub generation: String,
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkView {
    pub card: WorkCard,
    pub detail: WorkDetail,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryPage {
    pub history_id: Id,
    pub revision: u32,
    pub view: HistoryView,
}

/// Why a request was refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Problem {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    /// The copies to choose from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<Choice>>,
    /// What is being played.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playing: Option<Box<LaunchReceipt>>,
    /// The history revision that would be replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_revision: Option<u32>,
}
