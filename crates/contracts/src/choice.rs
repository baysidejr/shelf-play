use serde::{Deserialize, Serialize};

/// What films open in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FilmPlayer {
    /// The program that this computer uses for each kind of file.
    System,
    PowerDvd,
    Vlc,
    /// The program that the owner named in `player.json`.
    Own,
}

/// How loud the sounds of the themes are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sounds {
    Off,
    Quiet,
    #[default]
    Normal,
}

/// A collection of facts about games that wants a key of the owner's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scraper {
    #[default]
    Off,
    Igdb,
    TheGamesDb,
}

/// What the owner chose for this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChoicesView {
    /// Whether the TV app opens when the owner signs in. `None` when it is not installed.
    pub opens_at_sign_in: Option<bool>,
    pub player: FilmPlayer,
    /// The players that are there.
    pub players: Vec<FilmPlayer>,
    pub large_text: bool,
    /// Whether everything moves at once instead of gliding.
    pub reduced_motion: bool,
    pub sounds: Sounds,
    /// Whether GOG and Steam are asked about the games on the shelves.
    pub store_facts: bool,
    /// Fills the gaps that the stores leave.
    pub scraper: Scraper,
    /// Whether events of histories get pictures from the pages that they name and from the stores.
    pub timeline_pictures: bool,
    /// Whether a display on the front of this computer shows what plays.
    pub front_panel: bool,
}

/// Changes what it names, and leaves the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Choose {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens_at_sign_in: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<FilmPlayer>,
    /// Such as `US`. Prices in the stores depend on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_text: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reduced_motion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sounds: Option<Sounds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store_facts: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scraper: Option<Scraper>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_pictures: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub front_panel: Option<bool>,
}
