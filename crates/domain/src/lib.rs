//! Library identities and game histories. Knows nothing about providers, databases or Godot.

mod history;
mod id;
mod library;

pub use history::{Artifact, ArtifactKind, Category, Chapter, Event, Evidence, Precision, Story};
pub use id::{Id, InvalidId};
pub use library::{Edition, Installation, Library, LibraryError, Provider, Source, Work, WorkKind};
