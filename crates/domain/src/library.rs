use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{About, Id};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkKind {
    Game,
    Movie,
}

impl WorkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Game => "game",
            Self::Movie => "movie",
        }
    }
}

/// Declared in display order. No provider gets priority from this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Gog,
    Steam,
    Disc,
    File,
    Cartridge,
}

impl Provider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gog => "gog",
            Self::Steam => "steam",
            Self::Disc => "disc",
            Self::File => "file",
            Self::Cartridge => "cartridge",
        }
    }
}

/// A title, however many releases or copies of it exist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Work {
    pub id: Id,
    pub kind: WorkKind,
    pub title: String,
    pub sort_title: String,
    pub summary: Option<String>,
    pub art_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
}

/// A release of a work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edition {
    pub id: Id,
    pub work_id: Id,
    pub label: String,
}

/// A copy or entitlement of an edition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub id: Id,
    pub edition_id: Id,
    pub work_id: Id,
    pub provider: Provider,
    pub external_id: String,
}

/// A place where a source can currently be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Installation {
    pub id: Id,
    pub source_id: Id,
    pub root_ref: String,
    pub relative_path: String,
    pub available: bool,
}

/// One installed copy that a scan saw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Found {
    pub kind: WorkKind,
    pub provider: Provider,
    /// The provider's own ID for this release.
    pub external_id: String,
    pub title: String,
    /// Relative to the root, with forward slashes.
    pub relative_path: String,
}

/// Picture files on this computer that belong to one copy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pictures {
    pub cover: Option<PathBuf>,
    /// A wide picture without the title in it.
    pub backdrop: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Library {
    pub works: Vec<Work>,
    pub editions: Vec<Edition>,
    pub sources: Vec<Source>,
    pub installations: Vec<Installation>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LibraryError {
    #[error("{kind} {id} is listed twice")]
    Duplicate { kind: &'static str, id: Id },
    #[error("{kind} {id} refers to missing {target}")]
    Missing {
        kind: &'static str,
        id: Id,
        target: Id,
    },
    #[error("source {id} belongs to {actual}, but its edition belongs to {expected}")]
    WrongWork { id: Id, actual: Id, expected: Id },
    #[error("source {id} repeats an external identity")]
    DuplicateExternalId { id: Id },
    #[error("installation {id} leaves its root")]
    UnsafePath { id: Id },
}

impl Library {
    /// Checks the relationships that `schemas/library.sql` also enforces.
    pub fn validate(&self) -> Result<(), LibraryError> {
        let works = index("work", &self.works, |work| &work.id)?;
        let editions = index("edition", &self.editions, |edition| &edition.id)?;
        let sources = index("source", &self.sources, |source| &source.id)?;
        index("installation", &self.installations, |item| &item.id)?;

        for edition in &self.editions {
            require("edition", &edition.id, &works, &edition.work_id)?;
        }
        let mut external = Vec::new();
        for source in &self.sources {
            let edition = require("source", &source.id, &editions, &source.edition_id)?;
            if edition.work_id != source.work_id {
                return Err(LibraryError::WrongWork {
                    id: source.id.clone(),
                    actual: source.work_id.clone(),
                    expected: edition.work_id.clone(),
                });
            }
            let identity = (source.provider, &source.external_id);
            if external.contains(&identity) {
                return Err(LibraryError::DuplicateExternalId {
                    id: source.id.clone(),
                });
            }
            external.push(identity);
        }
        for item in &self.installations {
            require("installation", &item.id, &sources, &item.source_id)?;
            if !is_contained(&item.relative_path) {
                return Err(LibraryError::UnsafePath {
                    id: item.id.clone(),
                });
            }
        }
        Ok(())
    }

    /// Works in the stable browsing order: sort title, then ID.
    pub fn sorted_works(&self) -> Vec<&Work> {
        let mut works: Vec<_> = self.works.iter().collect();
        works.sort_by(|a, b| (&a.sort_title, &a.id).cmp(&(&b.sort_title, &b.id)));
        works
    }

    pub fn sources_of<'a>(&'a self, work: &'a Id) -> impl Iterator<Item = &'a Source> {
        self.sources
            .iter()
            .filter(move |source| source.work_id == *work)
    }

    pub fn is_source_available(&self, source: &Id) -> bool {
        self.installations
            .iter()
            .any(|item| item.source_id == *source && item.available)
    }

    pub fn is_work_available(&self, work: &Id) -> bool {
        self.sources_of(work)
            .any(|source| self.is_source_available(&source.id))
    }
}

fn index<'a, T>(
    kind: &'static str,
    items: &'a [T],
    id: impl Fn(&T) -> &Id,
) -> Result<BTreeMap<Id, &'a T>, LibraryError> {
    let mut found = BTreeMap::new();
    for item in items {
        let id = id(item).clone();
        if found.insert(id.clone(), item).is_some() {
            return Err(LibraryError::Duplicate { kind, id });
        }
    }
    Ok(found)
}

fn require<'a, T>(
    kind: &'static str,
    id: &Id,
    targets: &BTreeMap<Id, &'a T>,
    target: &Id,
) -> Result<&'a T, LibraryError> {
    targets
        .get(target)
        .copied()
        .ok_or_else(|| LibraryError::Missing {
            kind,
            id: id.clone(),
            target: target.clone(),
        })
}

/// The form that decides the browsing order and that searches look in.
pub fn sort_title(title: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title.to_lowercase();
    ["the ", "an ", "a "]
        .iter()
        .find_map(|article| title.strip_prefix(article))
        .unwrap_or(&title)
        .to_owned()
}

/// Whether a path stays inside the root it is relative to.
pub fn is_contained(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains([':', '\\'])
        && path.split('/').all(|part| part != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> Id {
        value.try_into().unwrap()
    }

    fn sample() -> Library {
        let work = |name: &str| Work {
            id: id(name),
            kind: WorkKind::Game,
            title: name.into(),
            sort_title: name.into(),
            summary: None,
            art_id: None,
            about: None,
        };
        Library {
            works: vec![work("b"), work("a")],
            editions: vec![Edition {
                id: id("a-first"),
                work_id: id("a"),
                label: "First".into(),
            }],
            sources: vec![Source {
                id: id("gog-a"),
                edition_id: id("a-first"),
                work_id: id("a"),
                provider: Provider::Gog,
                external_id: "1".into(),
            }],
            installations: vec![Installation {
                id: id("local-a"),
                source_id: id("gog-a"),
                root_ref: "games".into(),
                relative_path: "a/start".into(),
                available: true,
            }],
        }
    }

    #[test]
    fn a_consistent_library_passes_and_sorts() {
        let library = sample();
        library.validate().unwrap();
        let order: Vec<_> = library
            .sorted_works()
            .iter()
            .map(|w| w.id.as_str())
            .collect();
        assert_eq!(order, ["a", "b"]);
        assert!(library.is_work_available(&id("a")));
        assert!(!library.is_work_available(&id("b")));
    }

    #[test]
    fn a_source_cannot_claim_another_work() {
        let mut library = sample();
        library.sources[0].work_id = id("b");
        assert!(matches!(
            library.validate(),
            Err(LibraryError::WrongWork { .. })
        ));
    }

    #[test]
    fn broken_references_and_duplicates_are_rejected() {
        let mut library = sample();
        library.editions[0].work_id = id("missing");
        assert!(matches!(
            library.validate(),
            Err(LibraryError::Missing { .. })
        ));

        let mut library = sample();
        library.works.push(library.works[0].clone());
        assert!(matches!(
            library.validate(),
            Err(LibraryError::Duplicate { .. })
        ));

        let mut library = sample();
        let mut copy = library.sources[0].clone();
        copy.id = id("gog-a-again");
        library.sources.push(copy);
        assert!(matches!(
            library.validate(),
            Err(LibraryError::DuplicateExternalId { .. })
        ));
    }

    #[test]
    fn articles_and_spacing_do_not_change_the_order() {
        for (title, expected) in [
            ("The  Longest Journey", "longest journey"),
            ("A Boy and His Blob", "boy and his blob"),
            ("Another World", "another world"),
            ("The", "the"),
        ] {
            assert_eq!(sort_title(title), expected);
        }
    }

    #[test]
    fn installation_paths_stay_inside_their_root() {
        for bad in ["", "/a", "../a", "a/../b", "a/..", "C:/a", "a\\b"] {
            let mut library = sample();
            library.installations[0].relative_path = bad.into();
            assert!(
                matches!(library.validate(), Err(LibraryError::UnsafePath { .. })),
                "{bad}"
            );
        }
    }
}
