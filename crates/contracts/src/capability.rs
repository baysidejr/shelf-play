use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Available,
    /// The owner can change this.
    NeedsSetup,
    /// Works on this system, but not at this moment.
    Unavailable,
    /// Does not work on this system, or in this version.
    Unsupported,
}

/// Whether one thing works on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capability {
    /// Such as `play.gog`. Stays the same between versions.
    pub id: String,
    pub label: String,
    pub status: Status,
    /// Why it does not work, and what to do about it. Always there unless it is available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapabilityReport {
    /// `windows`, `linux` or `macos`.
    pub system: String,
    pub capabilities: Vec<Capability>,
}

/// What the service counted since it started. Says nothing about titles or files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Diagnostics {
    /// In seconds since 1970.
    pub since: u64,
    pub answers: u64,
    /// Those that took longer than a tenth of a second.
    pub slow_answers: u64,
    /// How many requests were open at the same time.
    pub most_waiting: u64,
    /// Games and films that were handed to a player or store.
    pub started: u64,
    pub failed: u64,
    /// Nobody can say whether these started.
    pub unclear: u64,
    pub taps: u64,
    /// How often the program for the reader stopped answering.
    pub reader_lost: u64,
    pub problems: u64,
}
