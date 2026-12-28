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
