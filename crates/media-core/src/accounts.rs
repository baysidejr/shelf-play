//! The owner's accounts at GOG and Steam. Their games are on the shelves whether or not they are installed, and
//! come to this computer from here. No store goes before the other.

use std::sync::Arc;
use std::time::Duration;

use contracts::{Account, AccountGame, AccountsView, GameTask, StoreName, TaskState};
use domain::Provider;
use library::{Library, LibraryError};
use tokio::process::Child;
use tokio::sync::{Mutex, Notify};
use tokio::time::sleep;

use crate::gog_games::{GogError, GogGames};
use crate::log::Log;
use crate::steam_games::{SteamError, SteamGames};
use crate::stores::{Stores, VisitError};

/// What somebody buys elsewhere shows up within this time. What they buy here shows up at once.
const ASK_AGAIN: Duration = Duration::from_secs(3 * 60 * 60);
/// The internet may not be there yet right after the start.
const TRY_AGAIN: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error(transparent)]
    Gog(#[from] GogError),
    #[error(transparent)]
    Steam(#[from] SteamError),
    #[error(transparent)]
    Visit(#[from] VisitError),
    #[error(transparent)]
    Library(#[from] LibraryError),
}

pub struct Accounts {
    pub gog: Arc<GogGames>,
    pub steam: Arc<SteamGames>,
    stores: Arc<Stores>,
    library: Arc<Mutex<Library>>,
    /// Somebody may have bought something.
    pub ask_now: Notify,
    look_now: Arc<Notify>,
    log: Arc<Log>,
}

impl Accounts {
    pub fn new(
        gog: Arc<GogGames>,
        steam: Arc<SteamGames>,
        stores: Arc<Stores>,
        library: Arc<Mutex<Library>>,
        look_now: Arc<Notify>,
        log: Arc<Log>,
    ) -> Self {
        Self {
            gog,
            steam,
            stores,
            library,
            ask_now: Notify::new(),
            look_now,
            log,
        }
    }

    /// Keeps the shelves like the accounts, for as long as the service runs.
    pub async fn work(&self) {
        loop {
            let (gog, steam) = tokio::join!(self.ask_gog(), self.ask_steam());
            for result in [gog, steam] {
                if let Err(error) = result {
                    self.log.problem("the games of an account", &error);
                }
            }
            let is_silent = self
                .view_accounts()
                .iter()
                .any(|account| account.signed_in && !account.is_current);
            tokio::select! {
                () = sleep(if is_silent { TRY_AGAIN } else { ASK_AGAIN }) => {}
                () = self.ask_now.notified() => {}
            }
        }
    }

    async fn ask_gog(&self) -> Result<(), AccountError> {
        if let Some(games) = self.gog.refresh().await {
            self.library.lock().await.own(Provider::Gog, &games).await?;
            // For their covers and facts.
            self.look_now.notify_one();
        }
        Ok(())
    }

    async fn ask_steam(&self) -> Result<(), AccountError> {
        if !self.steam.is_signed_in() {
            return Ok(());
        }
        let options = self.steam.options();
        let asked = self
            .stores
            .visits
            .ask_steam(&options.about, &options.renew)
            .await?;
        match asked {
            // Somebody may have signed out meanwhile.
            Some(said) if self.steam.is_signed_in() => self.hear_steam(&said).await,
            _ => Ok(()),
        }
    }

    async fn hear_steam(&self, said: &str) -> Result<(), AccountError> {
        if let Some(games) = self.steam.hear(said)? {
            let mut library = self.library.lock().await;
            library.own(Provider::Steam, &games).await?;
            self.look_now.notify_one();
        }
        Ok(())
    }

    fn view_accounts(&self) -> Vec<Account> {
        vec![
            Account {
                store: StoreName::Gog,
                is_set_up: self.gog.is_set_up(),
                signed_in: self.gog.is_signed_in(),
                is_current: self.gog.is_current(),
            },
            Account {
                store: StoreName::Steam,
                is_set_up: self.stores.visits.is_set_up(),
                signed_in: self.steam.is_signed_in(),
                is_current: self.steam.is_current(),
            },
        ]
    }

    /// `busy` leaves out the games that nothing happens to.
    pub async fn view(self: &Arc<Self>, busy: bool) -> Result<AccountsView, AccountError> {
        let this = self.clone();
        let games = tokio::task::spawn_blocking(move || {
            let mut games = this.gog.games(busy);
            games.extend(this.steam.games(busy));
            games
        });
        let mut games = games.await.map_err(std::io::Error::other);
        let games = games
            .as_mut()
            .map_err(|error| LibraryError::Io(std::io::Error::other(error.to_string())))?;
        let mut library = self.library.lock().await;
        for game in games.iter_mut() {
            let copy = library.copy_of(provider(game.store), &game.id).await?;
            game.work_id = copy.map(|(work, _)| work);
        }
        drop(library);
        games.sort_by_cached_key(|game| (rank(game), game.title.to_lowercase()));
        Ok(AccountsView {
            accounts: self.view_accounts(),
            games: std::mem::take(games),
        })
    }

    /// Returns false for a game that the account doesn't have.
    pub async fn ask(
        self: &Arc<Self>,
        store: StoreName,
        id: String,
        task: Option<GameTask>,
    ) -> Result<bool, AccountError> {
        let this = self.clone();
        let done = tokio::task::spawn_blocking(move || match store {
            StoreName::Gog => Ok(this.gog.ask(&id, task)?),
            StoreName::Steam => Ok(this.steam.ask(&id, task)?),
        });
        done.await
            .map_err(|error| LibraryError::Io(std::io::Error::other(error)))?
    }

    /// Opens the store's own page in the window for the stores, so this service never sees a password. Pass
    /// what the window said to `signed_in`.
    pub async fn sign_in(&self, store: StoreName) -> Result<Child, AccountError> {
        let visits = &self.stores.visits;
        Ok(match store {
            StoreName::Gog => {
                if !self.gog.is_set_up() {
                    return Err(GogError::NoProgram.into());
                }
                let (page, until) = self.gog.sign_in_page();
                visits.sign_in(store, page, until).await?
            }
            StoreName::Steam => {
                let options = self.steam.options();
                visits
                    .sign_in_to_steam(&options.sign_in, &options.renew)
                    .await?
            }
        })
    }

    /// The window says nothing when somebody closes it.
    pub async fn signed_in(&self, store: StoreName, said: &str) -> Result<(), AccountError> {
        match store {
            StoreName::Gog => {
                let (_, until) = self.gog.sign_in_page();
                if let Some(address) = said.lines().find(|line| line.starts_with(until)) {
                    self.gog.sign_in(address).await?;
                    self.ask_now.notify_one();
                }
                Ok(())
            }
            StoreName::Steam => self.hear_steam(said).await,
        }
    }

    /// Takes away the sign-in, here and in the window for the stores. Installed games stay.
    pub async fn sign_out(&self, store: StoreName) -> Result<(), AccountError> {
        self.stores.visits.forget(store).await?;
        match store {
            StoreName::Gog => self.gog.sign_out()?,
            StoreName::Steam => self.steam.sign_out()?,
        }
        let mut library = self.library.lock().await;
        Ok(library.own(provider(store), &[]).await?)
    }
}

fn provider(store: StoreName) -> Provider {
    match store {
        StoreName::Gog => Provider::Gog,
        StoreName::Steam => Provider::Steam,
    }
}

fn rank(game: &AccountGame) -> u8 {
    match game.state {
        Some(TaskState::Running) => 0,
        Some(TaskState::Waiting) => 1,
        Some(TaskState::Failed) => 2,
        None => 3,
    }
}
