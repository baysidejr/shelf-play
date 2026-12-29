//! Library identities, game histories and theme rotation. Knows nothing about providers, databases or Godot.

mod about;
mod history;
mod id;
mod library;
mod rotation;

pub use about::{About, Origin, Rating};
pub use history::{Artifact, ArtifactKind, Category, Chapter, Event, Evidence, Precision, Story};
pub use id::{Id, InvalidId};
pub use library::{
    Edition, Found, Installation, Library, LibraryError, Pictures, Provider, Source, Work,
    WorkKind, is_contained, sort_title,
};
pub use rotation::{Day, Mode, Rotation};
