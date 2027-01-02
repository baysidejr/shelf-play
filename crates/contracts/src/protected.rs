use serde::{Deserialize, Serialize};

use crate::DiscKind;

/// Whether this computer can play discs of one kind that have copy protection. Only our own system can learn it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProtectedState {
    Off,
    /// It gets what it needs from the internet.
    Getting,
    On,
    /// The last try to get it failed.
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProtectedDiscs {
    pub dvd: ProtectedState,
    pub bluray: ProtectedState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AskProtectedDiscs {
    pub kind: DiscKind,
    pub on: bool,
}
