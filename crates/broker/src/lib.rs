//! The one way to start a game or movie. A button, a history event, a tag and a cartridge all end
//! up here, so they all follow the same rules.

use std::sync::Arc;

use contracts::{LaunchReceipt, LaunchRequest, LaunchState};
use domain::Id;
use library::{Installed, Library, LibraryError, Origin, Refusal, Reserved};
use tokio::sync::{Mutex, oneshot};

/// Starts copies on this computer.
pub trait Launcher: Send + Sync {
    /// Checks that the copy is still there and starts it once. Never tries again by itself.
    /// Has to give up at some point, because nothing else can start until it answers.
    fn start(&self, copy: &Installed) -> impl Future<Output = Started> + Send;
}

/// What the launcher saw when a program ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Over,
    /// It ended so soon that it may have opened another program, or crashed.
    Unclear,
    /// It never got to what it should start. The code says why.
    Failed(&'static str),
}

#[derive(Debug)]
pub enum Started {
    /// The program runs, and this tells when it ends.
    Running(oneshot::Receiver<End>),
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
        let mut end = None;
        let (state, error) = match self.launcher.start(&copy).await {
            Started::Running(told) => {
                end = Some(told);
                (LaunchState::Running, None)
            }
            Started::HandedOff => (LaunchState::HandedOff, None),
            Started::No(code) => (LaunchState::Failed, Some(code)),
            Started::Unknown => (LaunchState::Unknown, None),
        };
        let mut library = self.library.lock().await;
        let receipt = library.advance(&receipt.id, state, error).await?;
        if let Some(end) = end {
            tokio::spawn(record_end(self.library.clone(), receipt.id.clone(), end));
        }
        Ok(Ok(receipt))
    }
}

async fn record_end(library: Arc<Mutex<Library>>, id: Id, end: oneshot::Receiver<End>) {
    let (state, error) = match end.await {
        Ok(End::Over) => (LaunchState::Ended, None),
        Ok(End::Failed(code)) => (LaunchState::Failed, Some(code)),
        Ok(End::Unclear) | Err(_) => (LaunchState::Unknown, None),
    };
    // It is unknown already when something else was started meanwhile. Only a certain end is news.
    let result = library.lock().await.advance(&id, state, error).await;
    if let Err(error) = result
        && !matches!(error, LibraryError::Transition(..))
    {
        eprintln!("broker: {error}");
    }
}
