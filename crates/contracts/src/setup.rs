use serde::{Deserialize, Serialize};

/// A service on the internet that the owner has a key of their own for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyName {
    /// The Movie Database.
    Tmdb,
    /// Claude.
    Anthropic,
    /// Where people share timelines.
    Github,
    /// Facts about games. Its key is the ID and the secret of an app at Twitch, with a colon between them.
    Igdb,
    /// Facts about games.
    TheGamesDb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyState {
    Missing,
    /// There is one, and nobody asked the service about it since the start.
    Kept,
    Works,
    Refused,
    /// The service did not answer.
    Silent,
}

/// The key itself never leaves `media-core`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeyView {
    pub name: KeyName,
    pub state: KeyState,
    /// It is encrypted on the disk.
    pub locked: bool,
}

/// An empty key takes away the one that is there.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeepKey {
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderContents {
    Steam,
    Gog,
    Movies,
    /// One game that the owner wrote into `roots.json`.
    Manual,
}

/// A folder that the owner approved. Only Settings shows its path, and a theme never gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderView {
    pub name: String,
    pub path: String,
    pub contents: FolderContents,
    pub is_there: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FoldersView {
    pub folders: Vec<FolderView>,
    /// What the owner took off the list. Nothing adds these again by itself.
    pub left_out: Vec<FolderView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddFolder {
    pub path: String,
    /// Without this, `media-core` looks into the folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contents: Option<FolderContents>,
}
