//! The authoring service. Theme Studio and the MCP bridge both edit projects through it, so there
//! is one journal, one undo history and one set of rules.

mod assets;
mod change;
pub mod client;
mod diff;
mod document;
mod error;
mod import;
mod package;
mod preview;
pub mod server;
mod workspace;

pub use assets::Asset;
pub use diff::Difference;
pub use error::{Problem, StudioError};
pub use preview::godot;
pub use workspace::{Applied, Caller, Grant, Notice, Project, Saved, Snapshot, Workspace};
