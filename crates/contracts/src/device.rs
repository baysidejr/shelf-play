use domain::Id;
use serde::{Deserialize, Serialize};

use crate::DeviceState;

/// What is connected to this computer. Holds no paths and no serial numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DevicesView {
    pub disc: DeviceState,
    pub cartridge: DeviceState,
    pub drives: Vec<Drive>,
    pub disc_drives: Vec<DiscDriveView>,
}

/// A drive for DVDs or Blu-rays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscDriveView {
    /// Another one for every disc.
    pub id: Id,
    pub name: String,
    pub has_disc: bool,
    pub film: Option<DiscFilm>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscFilm {
    pub title: String,
    pub kind: DiscKind,
    /// Its title in the library, once it was played.
    pub work_id: Option<Id>,
    pub source_id: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiscKind {
    Dvd,
    Bluray,
}

/// A drive that is a cartridge, or could become one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Drive {
    /// Another one after every connection, so that nothing happens to a drive that was swapped.
    pub id: Id,
    pub name: String,
    /// `empty` for a drive that is no cartridge.
    pub state: DeviceState,
    /// The game that the owner approved.
    pub cartridge: Option<CartridgeSummary>,
    /// Why it needs a review.
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CartridgeSummary {
    pub id: Id,
    pub work_id: Id,
    pub source_id: Id,
    pub title: String,
}

/// A game on a drive that the owner can approve.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DriveGame {
    pub id: Id,
    pub title: String,
    /// GOG's own ID, for a game from there.
    pub gog: Option<String>,
    /// The same release is in the library already.
    pub work_id: Option<Id>,
    /// A title with the same name, which may be the same game.
    pub alike: Option<TitleMatch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TitleMatch {
    pub work_id: Id,
    pub title: String,
}

/// The owner approved one game on one drive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegisterCartridge {
    pub drive_id: Id,
    pub game_id: Id,
    /// The title it belongs to. Without this the game gets a title of its own.
    #[serde(default)]
    pub work_id: Option<Id>,
}

/// The games that can go on a cartridge, and the copy that is being made or was made last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopiesView {
    pub games: Vec<InstalledGame>,
    pub current: Option<CopyView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstalledGame {
    /// GOG's own ID.
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyView {
    pub title: String,
    /// What the owner calls the drive.
    pub drive: String,
    pub state: CopyState,
    pub percent: u8,
    /// Why it did not work, and what to do about it.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyState {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyGame {
    pub drive_id: Id,
    /// GOG's own ID.
    pub game_id: String,
}
