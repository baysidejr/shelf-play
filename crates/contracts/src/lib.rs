//! What the screens receive: display projections, and the fixtures that stand in for a library.

mod appearance;
mod fixture;
mod launch;
mod projection;
mod service;

pub use appearance::{
    ActivatePackage, Appearance, AppearanceView, ShownTheme, ThemeMode, WaitingPackage,
};
pub use fixture::{ArtFallback, DeviceState, Devices, Fixture, FixtureError, LaunchAdapter};
pub use launch::{Anchor, Choice, LaunchReceipt, LaunchRequest, LaunchState};
pub use projection::{
    EditionSummary, Highlight, HistoryView, Place, Projection, SourceSummary, WorkCard, WorkDetail,
};
pub use service::{
    API_VERSION, Change, Changes, HistoryPage, Problem, Profile, Snapshot, WorkPage, WorkView,
};
