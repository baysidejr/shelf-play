use domain::{Id, Library, LibraryError, Story, WorkKind};
use serde::{Deserialize, Serialize};

/// A fixed, synthetic library for previews, simulations and tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fixture {
    pub id: Id,
    pub clock_ms: u64,
    pub profile: Id,
    pub launch_adapter: LaunchAdapter,
    pub art_fallback: ArtFallback,
    pub devices: Devices,
    pub selection: Option<Id>,
    pub recent: Vec<Id>,
    /// Story IDs, each stored as `stories/<id>.json`.
    pub stories: Vec<Id>,
    pub library: Library,
}

/// Fixtures can only record launches. There is deliberately no other choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LaunchAdapter {
    RecordOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArtFallback {
    Charcoal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Devices {
    pub disc: DeviceState,
    pub cartridge: DeviceState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeviceState {
    Empty,
    Ready,
    NeedsReview,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FixtureError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("{field} refers to missing work {id}")]
    MissingWork { field: &'static str, id: Id },
    #[error("a library with works needs a selection")]
    NoSelection,
    #[error("story {0} was not supplied")]
    MissingStory(Id),
    #[error("story {0} does not belong to a game in this library")]
    UnmatchedStory(Id),
    #[error("work {0} has more than one story")]
    RepeatedStory(Id),
}

impl Fixture {
    pub(crate) fn validate(&self, stories: &[Story]) -> Result<(), FixtureError> {
        self.library.validate()?;
        let exists = |id: &Id| self.library.works.iter().any(|work| work.id == *id);
        let named = self
            .selection
            .iter()
            .map(|id| ("selection", id))
            .chain(self.recent.iter().map(|id| ("recent", id)));
        for (field, id) in named {
            if !exists(id) {
                return Err(FixtureError::MissingWork {
                    field,
                    id: id.clone(),
                });
            }
        }
        if self.selection.is_none() && !self.library.works.is_empty() {
            return Err(FixtureError::NoSelection);
        }
        let mut covered: Vec<&Id> = Vec::new();
        for id in &self.stories {
            let story = stories
                .iter()
                .find(|story| story.id == *id)
                .ok_or_else(|| FixtureError::MissingStory(id.clone()))?;
            let is_game = self
                .library
                .works
                .iter()
                .any(|work| work.id == story.work_id && work.kind == WorkKind::Game);
            if !is_game {
                return Err(FixtureError::UnmatchedStory(id.clone()));
            }
            if covered.contains(&&story.work_id) {
                return Err(FixtureError::RepeatedStory(story.work_id.clone()));
            }
            covered.push(&story.work_id);
        }
        Ok(())
    }
}
