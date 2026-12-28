use domain::Id;
use serde::{Deserialize, Serialize};

/// How much of a disc is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupMode {
    /// Everything, with menus and extras.
    Disc,
    /// The longest title, as one video file.
    Film,
}

/// What saving a disc would mean, for the owner to agree to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupPlan {
    pub title: String,
    /// The size of everything on the disc. A single film is smaller.
    pub bytes: u64,
    pub destinations: Vec<Destination>,
}

/// A folder with films that the owner approved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Destination {
    pub name: String,
    /// `null` when the system does not say.
    pub free_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartBackup {
    pub disc_id: Id,
    pub mode: BackupMode,
    pub destination: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Probing,
    Running,
    Verifying,
    /// Too late to cancel.
    Publishing,
    Completed,
    Failed,
    /// The computer or the service stopped halfway.
    Interrupted,
    Cancelled,
    /// The owner has seen how it ended, and what was left of it is deleted.
    Cleared,
}

impl JobState {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Probing | Self::Running | Self::Verifying | Self::Publishing
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobView {
    pub id: Id,
    pub title: String,
    /// The disc drive that it uses.
    pub drive: String,
    pub state: JobState,
    /// `null` when nobody knows.
    pub percent: Option<u8>,
    /// Why it did not work, and what to do about it.
    pub reason: Option<String>,
}
