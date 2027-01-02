use serde::{Deserialize, Serialize};

/// The Media Center system that runs this computer. Only its own system has one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComputerView {
    pub version: String,
    /// Waits for the next start.
    pub next: Option<String>,
    /// What the owner can go back to.
    pub before: Option<String>,
    /// Whether it looks for an update now, or gets one.
    pub is_updating: bool,
    /// How much of the update is here. `None` while that is not known.
    pub update_percent: Option<u8>,
    /// Whether the last look for an update failed.
    pub update_failed: bool,
    /// Where the library and the games are. `None` when the system doesn't say.
    pub free_bytes: Option<u64>,
}

/// What the owner can tell this computer to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComputerTask {
    Sleep,
    Restart,
    TurnOff,
    /// Look for an update, and get it ready for the next start.
    Update,
    /// Restart with the system from before the last update.
    GoBack,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunOnComputer {
    pub task: ComputerTask,
}

/// What is open behind the TV app on our own system, such as a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Behind {
    /// What its window calls itself. Empty if it has no name.
    pub title: String,
}
