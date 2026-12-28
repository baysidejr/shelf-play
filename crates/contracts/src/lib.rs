//! What the screens receive: display projections, and the fixtures that stand in for a library.

mod appearance;
mod capability;
mod fixture;
mod launch;
mod projection;
mod service;

pub use appearance::{
    ActivatePackage, Appearance, AppearanceView, ShownTheme, ThemeMode, WaitingPackage,
};
pub use capability::{Capability, CapabilityReport, Status};
pub use fixture::{ArtFallback, DeviceState, Devices, Fixture, FixtureError, LaunchAdapter};
pub use launch::{Anchor, Choice, LaunchReceipt, LaunchRequest, LaunchState};
pub use projection::{
    EditionSummary, Highlight, HistoryView, Place, Projection, SourceSummary, WorkCard, WorkDetail,
};
pub use service::{
    API_VERSION, Change, Changes, Hello, HistoryPage, HomeResult, Problem, Profile, Snapshot,
    WorkPage, WorkView,
};
