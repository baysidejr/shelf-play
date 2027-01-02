use serde::{Deserialize, Serialize};

/// Whether another computer in the home network may sign in to this one. Only our own system has this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoteAccessView {
    /// Whose keys it takes. `None` while nobody gets in.
    pub github_name: Option<String>,
    /// Where this computer is in the home network.
    pub address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields,
    tag = "task"
)]
pub enum AskRemoteAccess {
    /// Takes the keys that this GitHub account has now, and no others.
    Allow {
        github_name: String,
    },
    Stop,
}
