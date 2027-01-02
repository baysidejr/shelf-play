//! What the screens receive: display projections, and the fixtures that stand in for a library.

mod accounts;
mod appearance;
mod capability;
mod choice;
mod computer;
mod connections;
mod device;
mod fixture;
mod job;
mod launch;
mod projection;
mod protected;
mod remote_access;
mod service;
mod setup;
mod store;
mod tag;
mod timeline;

pub use accounts::{Account, AccountGame, AccountsView, AskForGame, GameTask, TaskState};
pub use appearance::{
    ActivatePackage, Appearance, AppearanceView, ShownTheme, ThemeChoice, ThemeMode, WaitingPackage,
};
pub use capability::{Capability, CapabilityReport, Diagnostics, Status};
pub use choice::{ChoicesView, Choose, FilmPlayer, Scraper, Sounds};
pub use computer::{Behind, ComputerTask, ComputerView, RunOnComputer};
pub use connections::{
    AskBluetooth, AskSound, AskWifi, BluetoothDevice, BluetoothView, SoundOutput, SoundView,
    WifiNetwork, WifiView,
};
pub use device::{
    CartridgeSummary, CopiesView, CopyGame, CopyState, CopyView, DevicesView, DiscDriveView,
    DiscFilm, DiscKind, Drive, DriveGame, InstalledGame, RegisterCartridge, TitleMatch,
};
pub use fixture::{ArtFallback, DeviceState, Devices, Fixture, FixtureError, LaunchAdapter};
pub use job::{BackupMode, BackupPlan, Destination, JobState, JobView, StartBackup};
pub use launch::{Anchor, Choice, LaunchReceipt, LaunchRequest, LaunchState};
pub use projection::{
    EditionSummary, EventPicture, Highlight, HistoryView, Place, Projection, SourceSummary,
    WorkCard, WorkDetail,
};
pub use protected::{AskProtectedDiscs, ProtectedDiscs, ProtectedState};
pub use remote_access::{AskRemoteAccess, RemoteAccessView};
pub use service::{
    API_VERSION, Change, Changes, Hello, HistoryPage, HomeResult, Problem, Profile, Snapshot,
    WorkPage, WorkView,
};
pub use setup::{
    AddFolder, FolderContents, FolderView, FoldersView, KeepKey, KeyName, KeyState, KeyView,
};
pub use store::{
    StoreCountry, StoreGame, StoreName, StoreOffer, StorePage, StorePrice, StoreSettings,
    StoreShelf, VisitStore,
};
pub use tag::{TagNews, TagResult, TagTarget, TaggedTitle, TagsView};
pub use timeline::{
    CheckedCollection, CollectionState, CollectionView, DraftView, KeepTimeline, ShareTimelines,
    SharedTimelines, TimelineState, TimelineView, TimelinesView, WriteTimelines,
};
