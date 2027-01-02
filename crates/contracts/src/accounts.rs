use domain::Id;
use serde::{Deserialize, Serialize};

use crate::StoreName;

/// The owner's accounts at the stores, and the games that they have there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountsView {
    pub accounts: Vec<Account>,
    /// What gets done now comes first, then what waits, and then the rest by title.
    pub games: Vec<AccountGame>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Account {
    pub store: StoreName,
    /// Whether this computer can get games from there.
    pub is_set_up: bool,
    pub signed_in: bool,
    /// Whether the store answered lately. Otherwise this is what it said before.
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccountGame {
    pub store: StoreName,
    /// The store's own number for it.
    pub id: String,
    pub title: String,
    pub installed: bool,
    /// The title in the library, once it is there.
    pub work_id: Option<Id>,
    /// What gets done, or waits for its turn, or failed.
    pub task: Option<GameTask>,
    pub state: Option<TaskState>,
    /// `null` when nobody knows.
    pub percent: Option<u8>,
    /// Why it failed or what it waits for, and what to do about it.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameTask {
    Install,
    /// Gets the newest version, and repairs what is broken. Steam does that by itself.
    Update,
    /// Deletes the game. What it saved stays.
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskState {
    Waiting,
    Running,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AskForGame {
    pub store: StoreName,
    pub id: String,
    /// `null` takes back what was asked for.
    pub task: Option<GameTask>,
}
