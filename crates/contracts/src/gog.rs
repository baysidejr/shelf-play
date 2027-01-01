use domain::Id;
use serde::{Deserialize, Serialize};

/// The games of the owner's GOG account, and which of them are on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GogView {
    pub signed_in: bool,
    /// Whether GOG answered. Otherwise this is what it said before.
    pub is_current: bool,
    /// What gets done now comes first, then what waits, and then the rest by title.
    pub games: Vec<GogGame>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GogGame {
    /// GOG's own ID.
    pub id: String,
    pub title: String,
    pub installed: bool,
    /// The title in the library, once it is there.
    pub work_id: Option<Id>,
    /// What gets done, or waits for its turn, or failed.
    pub task: Option<GogTask>,
    pub state: Option<GogTaskState>,
    /// `null` when nobody knows.
    pub percent: Option<u8>,
    /// Why it failed, and what to do about it.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GogTask {
    Install,
    /// Gets the newest version, and repairs what is broken.
    Update,
    /// Deletes the game. What it saved stays.
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GogTaskState {
    Waiting,
    Running,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AskGog {
    pub id: String,
    /// `null` takes back what was asked for.
    pub task: Option<GogTask>,
}
