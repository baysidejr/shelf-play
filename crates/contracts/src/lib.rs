//! What the screens receive: display projections, and the fixtures that stand in for a library.

mod fixture;
mod projection;

pub use fixture::{ArtFallback, DeviceState, Devices, Fixture, FixtureError, LaunchAdapter};
pub use projection::{
    EditionSummary, Highlight, HistoryView, Place, Projection, SourceSummary, WorkCard, WorkDetail,
};
