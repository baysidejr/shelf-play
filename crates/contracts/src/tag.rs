use domain::Id;
use serde::{Deserialize, Serialize};

use crate::LaunchReceipt;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TagsView {
    /// Whether the program for the reader answers.
    pub connected: bool,
    /// How many tags start each title. Titles without one are left out.
    pub titles: Vec<TaggedTitle>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaggedTitle {
    pub work_id: Id,
    pub tags: u32,
}

/// What a tag starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TagTarget {
    pub work_id: Id,
    /// Without this, the copy that Play starts.
    #[serde(default)]
    pub source_id: Option<Id>,
}

/// What a tap led to, for a TV app to show. Never says which tag it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TagNews {
    pub kind: TagResult,
    /// What the tag starts, if it is paired.
    pub target: Option<TagTarget>,
    pub title: Option<String>,
    /// What was started, or what is still being played.
    pub launch: Option<LaunchReceipt>,
    /// What Zaparoo calls the reader. Only while somebody tries it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TagResult {
    /// No title belongs to this tag.
    Unknown,
    /// It has no number of its own, or something else acts on it too.
    Unusable,
    /// Somebody tries the reader out. The tag would start the title named here.
    Checked,
    /// The same, and a tag was taken away.
    Removed,
    Paired,
    /// Somebody wants to pair it, and it starts the title named here already.
    Taken,
    Started,
    /// Somebody has to choose a copy, or none is there.
    Choose,
    /// Something else is being played.
    Busy,
    Failed,
}
