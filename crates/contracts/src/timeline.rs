//! Histories that Claude writes when the owner asks for them.

use domain::Id;
use serde::{Deserialize, Serialize};

use crate::HistoryView;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimelineState {
    Waiting,
    Writing,
    /// The owner has to read it and say whether it stays.
    Draft,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimelineView {
    pub work_id: Id,
    /// The name of the game.
    pub title: String,
    pub state: TimelineState,
    /// How many events a draft has.
    pub events: usize,
    /// Why there is no draft, and what to do about it.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimelinesView {
    /// Whether there is a key for Claude.
    pub ready: bool,
    pub timelines: Vec<TimelineView>,
    /// The games on the shelves that have no history, no draft and no turn yet.
    pub without: usize,
    /// How many answers Claude has given so far, and about how many US cents they cost together.
    pub answers: u32,
    pub cents: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteTimelines {
    /// `null` stands for every game that has none.
    pub work_id: Option<Id>,
}

/// A draft for the owner to read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftView {
    pub view: HistoryView,
    /// How many events were left out, because no page that Claude found stands behind them.
    pub left_out: usize,
    /// The active revision of the history that this one would replace.
    pub replaces: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeepTimeline {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u32>,
}
