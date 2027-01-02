//! Opens the window with a store's own pages, one at a time. Each store has a folder of its own that keeps its
//! sign-in and cart, as a browser does. This service never looks inside. The vault has the cookies, which are
//! the sign-in, and lends them to the window.

use std::ffi::OsString;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

use contracts::StoreName;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, Notify};
use tokio::time::timeout;

use crate::vault::Vault;

/// What WebKit for Linux calls them, in the folder of a store.
const COOKIES: &str = "cookies";
/// A window that can't open is gone by then.
const OPENING: Duration = Duration::from_millis(1_500);

#[derive(Debug, thiserror::Error)]
pub enum VisitError {
    #[error("a store is open already")]
    Busy,
    #[error("the program for the stores is not installed")]
    NoProgram,
    #[error("the store could not be opened")]
    DidNotOpen,
    #[error(transparent)]
    Io(#[from] Error),
}

pub struct Visits {
    folder: PathBuf,
    vault: Arc<Vault>,
    window: Option<Vec<OsString>>,
    is_open: AtomicBool,
    /// Held by a window that shows nothing. A person never waits for one.
    hidden: Mutex<()>,
    hush: Notify,
}

impl Visits {
    /// `window` is the program with its first arguments. The usual one is in the folder of this service.
    pub fn new(data: &Path, vault: Arc<Vault>, window: Option<Vec<OsString>>) -> Self {
        Self {
            folder: data.join("stores"),
            vault,
            window: window.or_else(usual_window),
            is_open: AtomicBool::new(false),
            hidden: Mutex::default(),
            hush: Notify::new(),
        }
    }

    /// Whether the program for the stores is there.
    pub fn is_set_up(&self) -> bool {
        self.window.is_some()
    }

    /// `offer` is the page of a game, and what its button for the cart is called. Call `closed` once the
    /// window is gone.
    pub async fn open(
        &self,
        store: StoreName,
        cart: &str,
        offer: Option<(String, Option<String>)>,
    ) -> Result<Child, VisitError> {
        if self.is_open.swap(true, SeqCst) {
            return Err(VisitError::Busy);
        }
        let mut arguments: Vec<&str> = Vec::new();
        if let Some((page, item)) = &offer {
            arguments.extend(["--page", page]);
            arguments.extend(item.iter().flat_map(|item| ["--item", item]));
        }
        self.start(store, cart, &arguments).await
    }

    /// Opens a store's own sign-in, until the store leads to an address that starts with `until`. The window
    /// says that address on its standard output.
    pub async fn sign_in(
        &self,
        store: StoreName,
        page: &str,
        until: &str,
    ) -> Result<Child, VisitError> {
        if self.is_open.swap(true, SeqCst) {
            return Err(VisitError::Busy);
        }
        self.start(store, page, &["--until", until]).await
    }

    /// Opens Steam's own sign-in, until the window says which games the account has.
    pub async fn sign_in_to_steam(&self, page: &str, renew: &str) -> Result<Child, VisitError> {
        if self.is_open.swap(true, SeqCst) {
            return Err(VisitError::Busy);
        }
        self.start(StoreName::Steam, page, &["--games", renew])
            .await
    }

    /// The same without showing anything, for somebody who signed in before. `None` when a person has a store
    /// open, or opens one meanwhile.
    pub async fn ask_steam(&self, page: &str, renew: &str) -> Result<Option<String>, VisitError> {
        let _hidden = self.hidden.lock().await;
        let hush = self.hush.notified();
        tokio::pin!(hush);
        hush.as_mut().enable();
        if self.is_open.load(SeqCst) {
            return Ok(None);
        }
        let mut command = self.command(StoreName::Steam, page, &["--games", renew, "--hidden"])?;
        let window = command.kill_on_drop(true).spawn()?;
        tokio::select! {
            output = window.wait_with_output() => {
                Ok(Some(String::from_utf8_lossy(&output?.stdout).into_owned()))
            }
            () = hush => Ok(None),
        }
    }

    pub fn closed(&self) {
        self.is_open.store(false, SeqCst);
    }

    async fn start(
        &self,
        store: StoreName,
        cart: &str,
        more: &[&str],
    ) -> Result<Child, VisitError> {
        let result = self.open_window(store, cart, more).await;
        if result.is_err() {
            self.closed();
        }
        result
    }

    async fn open_window(
        &self,
        store: StoreName,
        cart: &str,
        more: &[&str],
    ) -> Result<Child, VisitError> {
        // Two windows can't share one profile.
        self.hush.notify_waiters();
        let _hidden = self.hidden.lock().await;
        let mut window = self.command(store, cart, more)?.spawn()?;
        match timeout(OPENING, window.wait()).await {
            Ok(Ok(end)) if !end.success() => Err(VisitError::DidNotOpen),
            _ => Ok(window),
        }
    }

    fn command(&self, store: StoreName, cart: &str, more: &[&str]) -> Result<Command, VisitError> {
        let window = self.window.as_deref().unwrap_or_default();
        let (program, first) = window.split_first().ok_or(VisitError::NoProgram)?;
        #[cfg(unix)]
        self.lend_cookies(store)?;
        let mut command = Command::new(program);
        command.args(first);
        command.args(["--store", name(store), "--cart", cart, "--profile"]);
        command.arg(self.folder.join(name(store))).args(more);
        // Only there may a program move the pointer. A Wayland session has room for such programs.
        if cfg!(target_os = "linux") {
            command.env("GDK_BACKEND", "x11");
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(command)
    }

    /// Forgets the sign-in and the cart that are kept here. The account at the store stays.
    pub async fn forget(&self, store: StoreName) -> Result<(), VisitError> {
        if self.is_open.swap(true, SeqCst) {
            return Err(VisitError::Busy);
        }
        self.hush.notify_waiters();
        let _hidden = self.hidden.lock().await;
        let profile = self.folder.join(name(store));
        let done = self
            .vault
            .forget(cookies(store), &profile.join(COOKIES))
            .and_then(|()| std::fs::remove_dir_all(profile));
        self.closed();
        match done {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            done => Ok(done?),
        }
    }

    /// Cookies from before the vault, also of a store that nobody opens any more.
    pub fn take_in_cookies(&self) -> Result<(), Error> {
        for store in [StoreName::Gog, StoreName::Steam] {
            let before = self.folder.join(name(store)).join(COOKIES);
            self.vault.take_in(cookies(store), &before)?;
        }
        Ok(())
    }

    /// The window finds them where it always looks.
    #[cfg(unix)]
    fn lend_cookies(&self, store: StoreName) -> Result<(), Error> {
        if self.vault.is_on() {
            let profile = self.folder.join(name(store));
            std::fs::create_dir_all(&profile)?;
            let here = profile.join(COOKIES);
            let lent = self.vault.lend(cookies(store), &here)?;
            if std::fs::read_link(&here).ok().as_ref() != Some(&lent) {
                let _ = std::fs::remove_file(&here);
                std::os::unix::fs::symlink(lent, here)?;
            }
        }
        Ok(())
    }

    /// Whether somebody opened this store here before.
    pub fn is_kept(&self, store: StoreName) -> bool {
        self.folder.join(name(store)).is_dir()
    }
}

fn usual_window() -> Option<Vec<OsString>> {
    let name = format!("store-window{}", std::env::consts::EXE_SUFFIX);
    let program = std::env::current_exe().ok()?.with_file_name(name);
    program.is_file().then(|| vec![program.into()])
}

fn cookies(store: StoreName) -> &'static str {
    match store {
        StoreName::Gog => "gog-cookies",
        StoreName::Steam => "steam-cookies",
    }
}

fn name(store: StoreName) -> &'static str {
    match store {
        StoreName::Gog => "gog",
        StoreName::Steam => "steam",
    }
}
