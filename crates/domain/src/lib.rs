//! Library identities, game histories and theme rotation. Knows nothing about providers, databases or Godot.

mod history;
mod id;
mod library;
mod rotation;

pub use history::{Artifact, ArtifactKind, Category, Chapter, Event, Evidence, Precision, Story};
pub use id::{Id, InvalidId};
pub use library::{Edition, Installation, Library, LibraryError, Provider, Source, Work, WorkKind};
pub use rotation::{Day, Mode, Rotation};
