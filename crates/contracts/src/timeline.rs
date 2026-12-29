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
    pub collection: CollectionView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionState {
    /// Nobody asked since the start.
    Waiting,
    Works,
    /// The last try did not work.
    Silent,
}

/// The timelines that people share, as far as they are about the games on the shelves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionView {
    pub state: CollectionState,
    /// How many games have the shared one.
    pub in_use: usize,
    /// Games that could have the shared one, once the owner says so. They have another history, or only the
    /// title is the same.
    pub offered: Vec<Id>,
    /// Games with a history that nobody has shared.
    pub own: Vec<Id>,
}

/// What a check for shared timelines brought.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CheckedCollection {
    pub added: usize,
    pub updated: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShareTimelines {
    /// `null` stands for every history that nobody has shared.
    pub work_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedTimelines {
    pub count: usize,
    /// Where to look at it.
    pub address: String,
    /// Whether somebody has to accept it before others get it.
    pub waits: bool,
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
