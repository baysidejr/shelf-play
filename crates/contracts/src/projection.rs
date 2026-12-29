use std::collections::BTreeMap;

use domain::{About, Chapter, Id, Library, Provider, Story, Work, WorkKind};
use serde::{Deserialize, Serialize};

use crate::{Devices, Fixture, FixtureError};

const RECENT_COUNT: usize = 3;

/// One item in a shelf or grid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkCard {
    pub id: Id,
    pub kind: WorkKind,
    pub title: String,
    pub providers: Vec<Provider>,
    pub available: bool,
    pub art_id: Option<Id>,
    pub history_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkDetail {
    pub summary: Option<String>,
    /// What stores and other collections say about it. Absent until one of them was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<About>,
    /// Wide artwork. Without it the cover backs `selection.backdrop`.
    pub backdrop_id: Option<Id>,
    /// Backs `selection.next` while this work is selected.
    pub next_id: Option<Id>,
    pub editions: Vec<EditionSummary>,
    pub sources: Vec<SourceSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditionSummary {
    pub id: Id,
    pub label: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceSummary {
    pub id: Id,
    pub edition_id: Id,
    pub provider: Provider,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryView {
    pub title: String,
    pub introduction: String,
    pub event_count: usize,
    pub highlights: Vec<Highlight>,
    pub chapters: Vec<Chapter>,
    /// Where this viewer left off. Absent until they open an event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// Pictures that this computer found for events, by event ID. They are no part of the history, so they are
    /// never shared with it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<Id, EventPicture>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EventPicture {
    pub asset_id: Id,
    /// Whose picture it is, to be shown with it, such as `Picture: example.com`.
    pub credit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Place {
    pub event_id: Id,
    /// The event they last read is gone, so this is the closest one that is left.
    pub replaced: bool,
    /// How many of the current events they have read.
    pub read: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Highlight {
    pub event_id: Id,
    pub title: String,
    pub display_date: String,
}

/// Everything a theme can show about a library, with no paths or launch details.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Projection {
    pub fixture_id: Id,
    pub selection: Option<Id>,
    pub recent: Vec<Id>,
    /// In browsing order. `library.games` and `library.movies` filter this by kind.
    pub cards: Vec<WorkCard>,
    pub details: BTreeMap<Id, WorkDetail>,
    pub histories: BTreeMap<Id, HistoryView>,
    pub devices: Devices,
}

impl Projection {
    pub fn new(fixture: &Fixture, stories: &[Story]) -> Result<Self, FixtureError> {
        fixture.validate(stories)?;
        let library = &fixture.library;
        let stories: Vec<_> = stories
            .iter()
            .filter(|story| fixture.stories.contains(&story.id))
            .collect();
        let works = library.sorted_works();
        let recent = recent(&fixture.recent, &works);
        let order: Vec<_> = recent
            .iter()
            .chain(works.iter().map(|work| &work.id))
            .collect();

        Ok(Self {
            fixture_id: fixture.id.clone(),
            selection: fixture.selection.clone(),
            cards: works
                .iter()
                .map(|work| card(library, &stories, work))
                .collect(),
            details: works
                .iter()
                .map(|work| (work.id.clone(), detail(library, &order, work)))
                .collect(),
            histories: stories
                .iter()
                .map(|story| (story.id.clone(), HistoryView::new(story)))
                .collect(),
            devices: fixture.devices,
            recent,
        })
    }
}

/// Recently played works, topped up from the games in browsing order.
fn recent(played: &[Id], works: &[&Work]) -> Vec<Id> {
    let mut recent = played.to_vec();
    for work in works {
        if recent.len() >= RECENT_COUNT {
            break;
        }
        if work.kind == WorkKind::Game && !recent.contains(&work.id) {
            recent.push(work.id.clone());
        }
    }
    recent
}

fn card(library: &Library, stories: &[&Story], work: &Work) -> WorkCard {
    let mut providers: Vec<_> = library.sources_of(&work.id).map(|s| s.provider).collect();
    providers.sort();
    providers.dedup();
    WorkCard {
        id: work.id.clone(),
        kind: work.kind,
        title: work.title.clone(),
        providers,
        available: library.is_work_available(&work.id),
        art_id: work.art_id.clone(),
        history_id: stories
            .iter()
            .find(|story| story.work_id == work.id)
            .map(|story| story.id.clone()),
    }
}

fn detail(library: &Library, order: &[&Id], work: &Work) -> WorkDetail {
    let sources: Vec<_> = library
        .sources_of(&work.id)
        .map(|source| SourceSummary {
            id: source.id.clone(),
            edition_id: source.edition_id.clone(),
            provider: source.provider,
            available: library.is_source_available(&source.id),
        })
        .collect();
    WorkDetail {
        summary: work.summary.clone(),
        about: work.about.clone(),
        backdrop_id: None,
        next_id: next(library, order, &work.id),
        editions: library
            .editions
            .iter()
            .filter(|edition| edition.work_id == work.id)
            .map(|edition| EditionSummary {
                id: edition.id.clone(),
                label: edition.label.clone(),
                available: sources
                    .iter()
                    .any(|source| source.edition_id == edition.id && source.available),
            })
            .collect(),
        sources,
    }
}

/// The first other playable work: recent works first, then browsing order.
fn next(library: &Library, order: &[&Id], current: &Id) -> Option<Id> {
    order
        .iter()
        .find(|id| **id != current && library.is_work_available(id))
        .map(|id| (*id).clone())
}

impl HistoryView {
    pub fn new(story: &Story) -> Self {
        Self {
            title: story.title.clone(),
            introduction: story.introduction.clone(),
            chapters: story.chapters.clone(),
            event_count: story.events().count(),
            highlights: story
                .highlights()
                .into_iter()
                .map(|event| Highlight {
                    event_id: event.id.clone(),
                    title: event.title.clone(),
                    display_date: event.display_date.clone(),
                })
                .collect(),
            place: None,
            pictures: BTreeMap::new(),
        }
    }
}
