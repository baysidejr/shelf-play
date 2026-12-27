//! The sample libraries. Every one is a small change to `mixed`, except for `empty`.

use contracts::{DeviceState, Fixture, Projection};
use domain::{Artifact, ArtifactKind, Event, Id, Story};

use crate::Result;

const LONG_TITLE: usize = 150;

/// What a screen receives for the sample library `name`.
///
/// Four of them match `mixed`: `large-text` and `reduced-motion` change how a theme is drawn, the
/// samples have no artwork yet, and nothing in a sample uses the network.
pub fn projection(name: &str, mut fixture: Fixture, mut stories: Vec<Story>) -> Result<Projection> {
    fixture.id = Id::try_from(name)?;
    match name {
        "empty" | "mixed" | "large-text" | "reduced-motion" | "offline" => {}
        "no-art" => {
            for work in &mut fixture.library.works {
                work.art_id = None;
            }
        }
        "no-story" => fixture.stories.clear(),
        "changed-cartridge" => fixture.devices.cartridge = DeviceState::NeedsReview,
        "long-title" => {
            let selected = fixture.selection.clone();
            for work in &mut fixture.library.works {
                if selected.as_ref() == Some(&work.id) {
                    let words = format!("{} and the ", work.title);
                    work.title = words.chars().cycle().take(LONG_TITLE).collect();
                }
            }
        }
        "no-edition" => {
            for event in events(&mut stories) {
                if event.play_work_id.is_some() {
                    event.edition_id = Some("missing-edition".try_into()?);
                }
            }
        }
        "missing-artifact" => {
            for event in events(&mut stories) {
                event.artifacts = vec![Artifact {
                    id: format!("{}-scan", event.id.as_str()).try_into()?,
                    kind: ArtifactKind::Image,
                    asset_id: "missing-image".try_into()?,
                    caption: "A scan that can't be loaded".into(),
                    alt: None,
                    transcript: None,
                    credit: "Synthetic example".into(),
                    rights: "Made up for this sample".into(),
                }];
            }
        }
        _ => return Err(format!("there is no recipe for the sample library {name:?}").into()),
    }
    Ok(Projection::new(&fixture, &stories)?)
}

fn events(stories: &mut [Story]) -> impl Iterator<Item = &mut Event> {
    stories
        .iter_mut()
        .flat_map(|story| &mut story.chapters)
        .flat_map(|chapter| &mut chapter.events)
}
