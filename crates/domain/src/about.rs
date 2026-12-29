use serde::{Deserialize, Serialize};

/// Where facts about a game came from. Declared in the order in which they count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Gog,
    Steam,
    Igdb,
    TheGamesDb,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gog => "gog",
            Self::Steam => "steam",
            Self::Igdb => "igdb",
            Self::TheGamesDb => "thegamesdb",
        }
    }
}

/// How well people like a game.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Rating {
    /// Players rate in GOG and Steam. IGDB collects the ratings of critics.
    pub origin: Origin,
    pub percent: u8,
    pub count: u32,
}

/// What a store or a collection of facts says about a game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct About {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The year of the first release.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    /// The one that fits best comes first.
    pub genres: Vec<String>,
    /// Such as `Single-player`.
    pub modes: Vec<String>,
    /// Such as `ESRB Teen`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age: Option<String>,
    pub ratings: Vec<Rating>,
    /// Everyone who said something that is in here.
    pub origins: Vec<Origin>,
}

impl About {
    /// One view of all that is known. `all` has the most trusted one first, and the later ones fill the gaps.
    pub fn together(all: impl IntoIterator<Item = Self>) -> Option<Self> {
        let mut all = all.into_iter();
        let mut whole = all.next()?;
        for more in all {
            whole.description = whole.description.or(more.description);
            // A store can name the day on which it began to sell an old game.
            whole.year = match (whole.year, more.year) {
                (Some(one), Some(other)) => Some(one.min(other)),
                (one, other) => one.or(other),
            };
            for (list, others) in [
                (&mut whole.developers, more.developers),
                (&mut whole.publishers, more.publishers),
                (&mut whole.genres, more.genres),
                (&mut whole.modes, more.modes),
            ] {
                if list.is_empty() {
                    *list = others;
                }
            }
            whole.age = whole.age.or(more.age);
            for rating in more.ratings {
                if whole.ratings.iter().all(|one| one.origin != rating.origin) {
                    whole.ratings.push(rating);
                }
            }
            for origin in more.origins {
                if !whole.origins.contains(&origin) {
                    whole.origins.push(origin);
                }
            }
        }
        Some(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_ones_fill_the_gaps() {
        let rating = |origin, percent| Rating {
            origin,
            percent,
            count: 10,
        };
        let gog = About {
            year: Some(2012),
            genres: vec!["Horror".into()],
            ratings: vec![rating(Origin::Gog, 70)],
            origins: vec![Origin::Gog],
            ..About::default()
        };
        let steam = About {
            description: Some("Demons.".into()),
            year: Some(2004),
            genres: vec!["Action".into()],
            ratings: vec![rating(Origin::Steam, 89), rating(Origin::Gog, 1)],
            origins: vec![Origin::Steam],
            ..About::default()
        };
        let whole = About::together([gog, steam]).unwrap();
        assert_eq!(whole.year, Some(2004), "the first release counts");
        assert_eq!(whole.genres, ["Horror"]);
        assert_eq!(whole.description.as_deref(), Some("Demons."));
        let percents: Vec<_> = whole.ratings.iter().map(|one| one.percent).collect();
        assert_eq!(percents, [70, 89], "each store has its own");
        assert_eq!(whole.origins, [Origin::Gog, Origin::Steam]);
        assert_eq!(About::together([]), None);
    }
}
