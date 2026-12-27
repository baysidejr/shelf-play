use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::Id;

const MAX_HIGHLIGHTS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Story {
    pub schema_version: u32,
    pub id: Id,
    pub work_id: Id,
    pub title: String,
    pub introduction: String,
    pub chapters: Vec<Chapter>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Chapter {
    pub id: Id,
    pub title: String,
    pub events: Vec<Event>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Event {
    pub id: Id,
    pub title: String,
    /// Only as precise as `precision`. Never padded with an invented month or day.
    pub date: Option<String>,
    pub precision: Precision,
    pub display_date: String,
    pub approximate: bool,
    pub category: Category,
    pub featured: bool,
    pub summary: String,
    pub body: String,
    pub sources: Vec<Evidence>,
    pub artifacts: Vec<Artifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play_work_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition_id: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Precision {
    Unknown,
    Year,
    Month,
    Day,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Development,
    Announcement,
    Release,
    PlatformRelease,
    Preservation,
    DrmFreeMilestone,
    Remaster,
    Expansion,
    Patch,
    Community,
    Trailer,
    Award,
    Cancellation,
    Other,
}

/// Every event cites at least one source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Evidence {
    Link { label: String, url: String },
    Asset { label: String, asset_id: Id },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Artifact {
    pub id: Id,
    pub kind: ArtifactKind,
    pub asset_id: Id,
    pub caption: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
    pub credit: String,
    pub rights: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtifactKind {
    Image,
    Audio,
    Video,
    Page,
}

impl Story {
    /// Events in author order, across chapters.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.chapters.iter().flat_map(|chapter| &chapter.events)
    }

    pub fn has_event(&self, id: &Id) -> bool {
        self.events().any(|event| event.id == *id)
    }

    /// Where someone who last read `id` goes on. `old` is a revision that had that event. If it
    /// is gone, this is the closest earlier event of `old` that is left, then the closest later
    /// one, then the first event.
    pub fn resume(&self, id: &Id, old: &Self) -> Option<&Event> {
        let before: Vec<_> = old.events().map(|event| &event.id).collect();
        let at = before.iter().position(|event| *event == id).unwrap_or(0);
        let (earlier, later) = before.split_at(at);
        std::iter::once(id)
            .chain(earlier.iter().rev().copied())
            .chain(later.iter().copied())
            .find_map(|wanted| self.events().find(|event| event.id == *wanted))
            .or_else(|| self.events().next())
    }

    /// Up to six events for a compact preview, in author order.
    ///
    /// Always keeps the first event, the last event and the earliest release. Featured events
    /// come next, then whichever event is farthest from everything already chosen.
    pub fn highlights(&self) -> Vec<&Event> {
        let events: Vec<_> = self.events().collect();
        if events.len() <= MAX_HIGHLIGHTS {
            return events;
        }
        let mut chosen = BTreeSet::from([0, events.len() - 1]);
        chosen.extend(
            events
                .iter()
                .position(|event| event.category == Category::Release),
        );
        for (index, event) in events.iter().enumerate() {
            if event.featured && chosen.len() < MAX_HIGHLIGHTS {
                chosen.insert(index);
            }
        }
        while chosen.len() < MAX_HIGHLIGHTS {
            let gap = |index: usize| chosen.iter().map(|c| c.abs_diff(index)).min();
            // `rev` makes `max_by_key` settle ties on the earlier event.
            let farthest = (0..events.len()).rev().max_by_key(|index| gap(*index));
            chosen.extend(farthest);
        }
        chosen.into_iter().map(|index| events[index]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn story(length: usize, edit: impl Fn(usize, &mut Event)) -> Story {
        let id = |value: String| Id::try_from(value).unwrap();
        let events = (0..length)
            .map(|index| {
                let mut event = Event {
                    id: id(format!("e{index}")),
                    title: String::new(),
                    date: None,
                    precision: Precision::Unknown,
                    display_date: String::new(),
                    approximate: false,
                    category: Category::Other,
                    featured: false,
                    summary: String::new(),
                    body: String::new(),
                    sources: vec![],
                    artifacts: vec![],
                    play_work_id: None,
                    edition_id: None,
                };
                edit(index, &mut event);
                event
            })
            .collect();
        Story {
            schema_version: 1,
            id: id("story".into()),
            work_id: id("work".into()),
            title: String::new(),
            introduction: String::new(),
            chapters: vec![Chapter {
                id: id("chapter".into()),
                title: String::new(),
                events,
            }],
        }
    }

    fn ids(story: &Story) -> Vec<&str> {
        story.highlights().iter().map(|e| e.id.as_str()).collect()
    }

    #[test]
    fn every_story_length_keeps_both_ends_without_repeats() {
        for length in 1..=200 {
            let story = story(length, |_, _| {});
            let picked = ids(&story);
            let unique: BTreeSet<_> = picked.iter().collect();
            assert_eq!(picked.len(), length.min(MAX_HIGHLIGHTS));
            assert_eq!(unique.len(), picked.len());
            assert_eq!(picked[0], "e0");
            assert_eq!(*picked.last().unwrap(), format!("e{}", length - 1));
        }
    }

    #[test]
    fn a_missing_event_gives_way_to_its_closest_neighbor() {
        let keep = |names: &[&str]| {
            let mut story = story(5, |_, _| {});
            let events = &mut story.chapters[0].events;
            events.retain(|event| names.contains(&event.id.as_str()));
            // The new order must not matter.
            events.reverse();
            story
        };
        let old = story(5, |_, _| {});
        let third = Id::try_from("e2").unwrap();
        for (left, expected) in [
            (vec!["e1", "e2", "e3"], "e2"),
            (vec!["e0", "e1", "e3"], "e1"),
            (vec!["e0", "e3", "e4"], "e0"),
            (vec!["e3", "e4"], "e3"),
        ] {
            let resumed = keep(&left).resume(&third, &old).unwrap().id.clone();
            assert_eq!(resumed.as_str(), expected, "{left:?}");
        }
        let stranger = Id::try_from("other").unwrap();
        assert_eq!(old.resume(&stranger, &old).unwrap().id.as_str(), "e0");
    }

    #[test]
    fn ties_go_to_the_earlier_event() {
        // 0 and 9 are fixed. 4 and 5 are equally far from both, so 4 wins.
        let picked = story(10, |_, _| {});
        assert!(ids(&picked).contains(&"e4"));
    }

    #[test]
    fn the_release_survives_many_featured_events() {
        let story = story(20, |index, event| {
            event.featured = (1..12).contains(&index);
            if index == 15 {
                event.category = Category::Release;
            }
        });
        assert_eq!(ids(&story), ["e0", "e1", "e2", "e3", "e15", "e19"]);
    }
}
