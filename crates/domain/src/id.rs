use std::fmt;

use serde::{Deserialize, Serialize};

const MAX_LENGTH: usize = 64;

/// A stable identifier: a lower-case letter, then lower-case letters, digits or hyphens.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(String);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("{0:?} is not a valid ID")]
pub struct InvalidId(String);

impl Id {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Id {
    type Error = InvalidId;

    fn try_from(value: String) -> Result<Self, InvalidId> {
        let valid = value.len() <= MAX_LENGTH
            && value.starts_with(|c: char| c.is_ascii_lowercase())
            && value
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if valid {
            Ok(Self(value))
        } else {
            Err(InvalidId(value))
        }
    }
}

impl TryFrom<&str> for Id {
    type Error = InvalidId;

    fn try_from(value: &str) -> Result<Self, InvalidId> {
        value.to_owned().try_into()
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_documented_shape() {
        for good in ["a", "steel-sky", "a1", &"a".repeat(64)] {
            assert!(Id::try_from(good).is_ok(), "{good}");
        }
        for bad in ["", "1a", "-a", "Steel", "a_b", "a/b", "é", &"a".repeat(65)] {
            assert!(Id::try_from(bad).is_err(), "{bad}");
        }
    }
}
