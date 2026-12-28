//! The service behind the TV app. One runs for each signed-in user, and it is the only program that
//! opens the library.

use std::fs::{self, File, TryLockError};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use broker::{Broker, Launcher, Started};
use home::Home;
use library::{Installed, Library, LibraryError};
use loopback::Endpoint;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

mod appearance;
mod capabilities;
mod home;
mod roots;
mod server;

pub use home::ask_home;
pub use roots::{Root, look_for_games, read_roots};

pub type Failure = Box<dyn std::error::Error + Send + Sync>;

/// A new drive or game shows up within this time.
const LOOK_AGAIN: Duration = Duration::from_secs(10 * 60);

/// Where the TV app finds the address and secret of the service.
pub fn endpoint_file(data: &Path) -> PathBuf {
    data.join("core.endpoint.json")
}

/// Runs until something fails. `Ok(None)` means that another one has this folder already.
/// `show_tv` brings up the TV app as well.
pub async fn run(
    data: &Path,
    launcher: impl Launcher + 'static,
    show_tv: bool,
) -> Result<Option<()>, Failure> {
    fs::create_dir_all(data)?;
    let lock = File::create(data.join("core.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(error)) => return Err(error.into()),
    }
    let library = Arc::new(Mutex::new(Library::open(data).await?));
    library.lock().await.first_profile().await?;
    let broker = Broker::new(library.clone(), launcher).await?;
    let themes = appearance::Themes::open(data)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let endpoint = Endpoint::new(listener.local_addr()?)?;
    endpoint.publish(&endpoint_file(data))?;
    let home = Arc::new(Home::new(data));
    let router = server::router(
        library.clone(),
        broker,
        themes,
        home.clone(),
        endpoint,
        data,
    );
    let show = async {
        if show_tv && let Err(error) = home.show(&library).await {
            eprintln!("media-core: {error}");
        }
        std::future::pending::<()>().await
    };
    tokio::select! {
        result = axum::serve(listener, router) => result?,
        result = keep_up(data, &library) => result?,
        () = show => {}
    }
    Ok(Some(()))
}

/// Looks for games now and then. The cached library answers meanwhile.
async fn keep_up(data: &Path, library: &Mutex<Library>) -> Result<(), LibraryError> {
    loop {
        match read_roots(data) {
            Ok(roots) => {
                for root in roots {
                    look_for_games(library, root).await?;
                }
            }
            // The shelves stay as they are until the file is right again.
            Err(error) => eprintln!("media-core: {error}"),
        }
        library.lock().await.forget_old_events().await?;
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Stands in until starting games has been tried on the media PC.
pub struct NotSetUp;

impl Launcher for NotSetUp {
    fn is_set_up(&self) -> bool {
        false
    }

    async fn start(&self, _: &Installed) -> Started {
        Started::No("NOT_SET_UP")
    }
}
