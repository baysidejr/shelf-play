//! The one way to start a game or movie. A button, a history event, a tag and a cartridge all end
//! up here, so they all follow the same rules.

use std::sync::Arc;

use contracts::{LaunchReceipt, LaunchRequest, LaunchState};
use domain::Id;
use library::{Installed, Library, LibraryError, Origin, Refusal, Reserved};
use tokio::sync::Mutex;

/// Starts copies on this computer.
pub trait Launcher: Send + Sync {
    /// Whether it can start anything on this computer.
    fn is_set_up(&self) -> bool {
        true
    }

    /// Checks that the copy is still there and starts it once. Never tries again by itself.
    /// Has to give up at some point, because nothing else can start until it answers.
    fn start(&self, copy: &Installed) -> impl Future<Output = Started> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Started {
    /// The program runs, and the launcher will notice when it ends.
    Running,
    /// Another program took over, such as a store client.
    HandedOff,
    /// It certainly did not start. The code says why.
    No(&'static str),
    Unknown,
}

pub struct Broker<L> {
    library: Arc<Mutex<Library>>,
    launcher: L,
}

impl<L: Launcher> Broker<L> {
    /// Settles what the last run left open. Call this once, before anything else can launch.
    pub async fn new(library: Arc<Mutex<Library>>, launcher: L) -> Result<Self, LibraryError> {
        library.lock().await.settle_launches().await?;
        Ok(Self { library, launcher })
    }

    /// Whether games can be started on this computer.
    pub fn is_set_up(&self) -> bool {
        self.launcher.is_set_up()
    }

    /// Asking again with the same key gives the same receipt and starts nothing. Run this in a task
    /// of its own: if it is dropped halfway, nobody records what happened.
    pub async fn launch(
        &self,
        profile: &Id,
        key: &str,
        origin: Origin,
        request: &LaunchRequest,
    ) -> Result<Result<LaunchReceipt, Refusal>, LibraryError> {
        let mut library = self.library.lock().await;
        let (receipt, copy) = match library.reserve(profile, key, origin, request).await? {
            Reserved::New(receipt, copy) => (receipt, copy),
            Reserved::Known(receipt) => return Ok(Ok(receipt)),
            Reserved::Refused(refusal) => return Ok(Err(refusal)),
        };
        // Written down first. If this fails, nothing has started.
        library
            .advance(&receipt.id, LaunchState::Dispatching, None)
            .await?;
        // Starting can take seconds, and the shelves stay usable meanwhile.
        drop(library);
        let (state, error) = match self.launcher.start(&copy).await {
            Started::Running => (LaunchState::Running, None),
            Started::HandedOff => (LaunchState::HandedOff, None),
            Started::No(code) => (LaunchState::Failed, Some(code)),
            Started::Unknown => (LaunchState::Unknown, None),
        };
        let mut library = self.library.lock().await;
        Ok(Ok(library.advance(&receipt.id, state, error).await?))
    }

    /// The launcher saw the program end.
    pub async fn ended(&self, id: &Id) -> Result<LaunchReceipt, LibraryError> {
        let mut library = self.library.lock().await;
        library.advance(id, LaunchState::Ended, None).await
    }
}
