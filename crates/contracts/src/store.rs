use domain::Id;
use serde::{Deserialize, Serialize};

/// A store on the internet. Both are equal here: neither comes first because of who it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreName {
    Gog,
    Steam,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoreShelf {
    Popular,
    Sale,
    New,
    /// What fits a title that somebody typed.
    Search,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorePage {
    pub games: Vec<StoreGame>,
    /// `null` after the last page.
    pub next: Option<u32>,
    /// Stores that did not answer. Their games are missing here.
    pub silent: Vec<StoreName>,
}

/// One game, however many stores sell it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreGame {
    pub title: String,
    /// Read it like a picture of the library.
    pub art: Option<Id>,
    /// Wide artwork.
    pub backdrop: Option<Id>,
    pub summary: Option<String>,
    pub year: Option<i32>,
    pub made_by: Option<String>,
    /// At least one, and at most one for each store.
    pub offers: Vec<StoreOffer>,
    /// The store with the lower price. `null` when they are equal, or can't be compared.
    pub lowest: Option<StoreName>,
    /// Stores that could not be asked in time whether they sell it. Asking for the page again helps.
    pub unknown: Vec<StoreName>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreOffer {
    pub store: StoreName,
    /// What the store calls the game.
    pub id: String,
    /// `null` when it can't be bought now.
    pub price: Option<StorePrice>,
    /// `windows`, `macos` and `linux`.
    pub systems: Vec<String>,
    /// Two stores can sell an old game and its remake under one name.
    pub year: Option<i32>,
    /// The title in the library that came from this store.
    pub owned: Option<Id>,
}

/// In the money of the country that was asked for, written as the store writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StorePrice {
    pub now: String,
    /// Without the discount, if there is one.
    pub before: Option<String>,
    /// Such as 75.
    pub percent_off: u8,
    pub is_free: bool,
}

/// What the owner can change about the stores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreSettings {
    /// The chosen country's code. `null` before somebody chose one.
    pub country: Option<String>,
    pub countries: Vec<StoreCountry>,
    /// Stores that were opened here, and may still be signed in.
    pub kept: Vec<StoreName>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreCountry {
    /// Such as `US`.
    pub code: String,
    pub name: String,
}

/// Opens the store's own pages, for a game or for the cart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisitStore {
    pub store: StoreName,
    /// An offer's ID. It goes into the cart. `null` opens the cart as it is.
    pub id: Option<String>,
}
