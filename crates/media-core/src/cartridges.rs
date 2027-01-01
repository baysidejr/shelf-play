//! Watches the drives, and decides whether one of them is a cartridge that may start its game.
//!
//! A drive only names a game. What starts is what the owner approved on this computer, and only while the
//! volume, its file, the program and the way it is started are all still the same.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use contracts::{CartridgeSummary, DeviceState, Drive, DriveGame, RegisterCartridge, TitleMatch};
use desktop::{DiscDrive, DiscWatch, Volume};
use domain::{Id, Provider};
use library::{Approved, Cartridge, Library, LibraryError};
use local_games::{CannotPlay, Manifest, OnCartridge, Payload, PlayTask, cartridge_task, games_on};
use serde_json::json;
use tokio::sync::{Mutex, Notify};

/// Often enough to answer somebody who just plugged one in.
const LOOK_AGAIN: Duration = Duration::from_secs(2);

type Listing = dyn Fn() -> Vec<Volume> + Send + Sync;
type DiscListing = dyn Fn(bool) -> Vec<DiscDrive> + Send + Sync;

/// Where the list of drives comes from. Tests bring their own.
#[derive(Clone)]
pub struct Drives {
    volumes: Arc<Listing>,
    discs: Arc<DiscListing>,
}

impl Drives {
    pub fn new(list: impl Fn() -> Vec<Volume> + Send + Sync + 'static) -> Self {
        Self {
            volumes: Arc::new(list),
            discs: Arc::new(|_| Vec::new()),
        }
    }

    /// Adds disc drives. The list is told whether to look for drives that were plugged in since.
    pub fn with_discs(self, list: impl Fn(bool) -> Vec<DiscDrive> + Send + Sync + 'static) -> Self {
        Self {
            discs: Arc::new(list),
            ..self
        }
    }

    pub fn list(&self) -> Vec<Volume> {
        (self.volumes)()
    }

    pub fn discs(&self, again: bool) -> Vec<DiscDrive> {
        (self.discs)(again)
    }
}

impl Default for Drives {
    fn default() -> Self {
        let discs = std::sync::Mutex::new(DiscWatch::default());
        Self::new(desktop::volumes).with_discs(move |again| {
            let mut discs = discs.lock().unwrap_or_else(PoisonError::into_inner);
            discs.list(again)
        })
    }
}

impl fmt::Debug for Drives {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Drives")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CartridgeError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("The drive is gone, or another one took its place.")]
    Gone,
    #[error("The drive could not be used: {0}.")]
    Drive(std::io::Error),
    #[error("The game on it does not say how it starts.")]
    CannotPlay,
    #[error("Its game is still running.")]
    InUse,
}

/// Why a cartridge may not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distrust {
    Missing,
    Changed,
}

#[derive(Clone)]
struct Slot {
    id: Id,
    volume: Volume,
    look: Look,
}

#[derive(Clone, PartialEq)]
enum Look {
    Plain,
    Ready(Cartridge),
    Review(Option<Cartridge>, &'static str),
}

pub struct Cartridges {
    drives: Drives,
    slots: Mutex<Slots>,
    poke: Notify,
}

#[derive(Default)]
struct Slots {
    connections: u64,
    list: Vec<Slot>,
}

impl Cartridges {
    pub fn new(drives: Drives) -> Self {
        Self {
            drives,
            slots: Mutex::default(),
            poke: Notify::new(),
        }
    }

    /// Follows drives as they come and go.
    pub async fn watch(&self, library: &Mutex<Library>) -> Result<(), LibraryError> {
        self.look(library, true).await?;
        loop {
            let again = tokio::select! {
                () = tokio::time::sleep(LOOK_AGAIN) => false,
                () = self.poke.notified() => true,
            };
            self.look(library, again).await?;
        }
    }

    /// Something suggests that a cartridge is not what it was.
    pub fn check_soon(&self) {
        self.poke.notify_one();
    }

    /// Looks at new drives, or `again` at all of them. Files on a drive that stays connected are not read
    /// every time, so that it can go to sleep. A launch checks them anyway.
    pub async fn look(&self, library: &Mutex<Library>, again: bool) -> Result<(), LibraryError> {
        let mut slots = self.slots.lock().await;
        let drives = self.drives.clone();
        let volumes = blocking(move || drives.list()).await?;
        let mut list = Vec::new();
        let mut changed = false;
        for volume in volumes {
            let before = slots
                .list
                .iter()
                .find(|slot| slot.volume == volume)
                .cloned();
            if let Some(before) = &before
                && !again
            {
                list.push(before.clone());
                continue;
            }
            let look = look_at(library, &volume).await?;
            let id = match before {
                Some(before) => {
                    changed |= before.look != look;
                    before.id
                }
                None => {
                    changed = true;
                    slots.connections += 1;
                    let id = format!("drive-{}", slots.connections);
                    Id::try_from(id).map_err(std::io::Error::other)?
                }
            };
            list.push(Slot { id, volume, look });
        }
        changed |= list.len() != slots.list.len();
        slots.list = list;
        if !changed && !again {
            return Ok(());
        }
        let ready: Vec<Id> = slots
            .list
            .iter()
            .filter_map(|slot| match &slot.look {
                Look::Ready(cartridge) => Some(cartridge.id.clone()),
                _ => None,
            })
            .collect();
        let mut library = library.lock().await;
        library.cartridges_here(&ready).await?;
        if changed {
            library.devices_changed().await?;
        }
        Ok(())
    }

    /// The drives to show, without those that games are found on already.
    pub async fn drives(
        &self,
        library: &Mutex<Library>,
        profile: &Id,
        known: &[PathBuf],
    ) -> Result<Vec<Drive>, LibraryError> {
        let list = self.slots.lock().await.list.clone();
        let mut drives = Vec::new();
        let mut library = library.lock().await;
        for slot in list {
            let (state, cartridge, reason) = match slot.look {
                Look::Plain if known.iter().any(|path| path.starts_with(&slot.volume.path)) => {
                    continue;
                }
                Look::Plain => (DeviceState::Empty, None, None),
                Look::Ready(cartridge) => (DeviceState::Ready, Some(cartridge), None),
                Look::Review(cartridge, reason) => {
                    (DeviceState::NeedsReview, cartridge, Some(reason.to_owned()))
                }
            };
            let cartridge = match cartridge {
                None => None,
                Some(found) => {
                    let work = library.work(&found.work_id, profile).await?;
                    work.map(|(card, _)| CartridgeSummary {
                        id: found.id,
                        work_id: found.work_id,
                        source_id: found.source_id,
                        title: card.title,
                    })
                }
            };
            drives.push(Drive {
                id: slot.id,
                name: slot.volume.name,
                state,
                cartridge,
                reason,
            });
        }
        Ok(drives)
    }

    /// The games on a drive that the owner can choose from.
    pub async fn games(
        &self,
        library: &Mutex<Library>,
        drive: &Id,
    ) -> Result<Vec<DriveGame>, CartridgeError> {
        let volume = self.volume(drive).await?;
        let found = blocking(move || games_on(&volume.path)).await?;
        let mut games = Vec::new();
        let mut library = library.lock().await;
        for game in found.map_err(CartridgeError::Drive)? {
            let work_id = match &game.payload.gog {
                Some(id) => library
                    .copy_of(Provider::Gog, id)
                    .await?
                    .map(|(work, _)| work),
                None => None,
            };
            let alike = match work_id {
                Some(_) => None,
                None => library.game_called(&game.title).await?,
            };
            games.push(DriveGame {
                id: payload_id(&game.payload)?,
                title: game.title,
                gog: game.payload.gog,
                work_id,
                alike: alike.map(|(work_id, title)| TitleMatch { work_id, title }),
            });
        }
        Ok(games)
    }

    /// Makes a drive a cartridge, because the owner said so: writes its file, and remembers exactly what may
    /// start.
    pub async fn register(
        &self,
        library: &Mutex<Library>,
        asked: &RegisterCartridge,
    ) -> Result<(), CartridgeError> {
        let volume = self.volume(&asked.drive_id).await?;
        let path = volume.path.clone();
        let games = blocking(move || games_on(&path)).await?;
        let mut chosen = None;
        for game in games.map_err(CartridgeError::Drive)? {
            if payload_id(&game.payload)? == asked.game_id {
                chosen = Some(game);
                break;
            }
        }
        let OnCartridge { title, payload } = chosen.ok_or(CartridgeError::Gone)?;
        let text = serde_json::to_string(&payload).map_err(std::io::Error::from);
        let text = text.map_err(LibraryError::Io)?;
        let work = asked.work_id.as_ref();
        let mut current = library.lock().await;
        let plan = current
            .plan_cartridge(&volume.id, &text, &title, work)
            .await?;
        drop(current);
        let manifest = Manifest::new(
            plan.cartridge_id.clone(),
            plan.work_id.clone(),
            plan.edition_id.clone(),
            asked.game_id.clone(),
        );
        let device = volume.id.clone();
        let approved = blocking(move || {
            let task = cartridge_task(&volume.path, &payload);
            let task = task.map_err(|_| CartridgeError::CannotPlay)?;
            let identity = identity(&volume.path, &task).map_err(CartridgeError::Drive)?;
            let text_on_drive = manifest
                .write(&volume.path)
                .map_err(CartridgeError::Drive)?;
            Ok::<_, CartridgeError>(Approved {
                device,
                manifest_digest: packaging::digest(text_on_drive.as_slice())
                    .map_err(CartridgeError::Drive)?,
                payload: text,
                identity,
            })
        })
        .await??;
        library
            .lock()
            .await
            .approve_cartridge(&plan, &approved)
            .await?;
        Ok(self.look(library, true).await?)
    }

    /// Lets go of a drive, so that it can be unplugged.
    pub async fn eject(&self, library: &Mutex<Library>, drive: &Id) -> Result<(), CartridgeError> {
        let look = self.slot(drive).await?.look;
        if let Look::Ready(cartridge) | Look::Review(Some(cartridge), _) = look
            && library.lock().await.is_in_use(&cartridge.source_id).await?
        {
            return Err(CartridgeError::InUse);
        }
        let volume = self.volume(drive).await?;
        let drives = self.drives.clone();
        let result = blocking(move || {
            desktop::eject(&volume.path)?;
            if drives.list().contains(&volume) {
                return Err(std::io::Error::other("a program still uses it"));
            }
            Ok(())
        });
        result.await?.map_err(CartridgeError::Drive)?;
        Ok(self.look(library, false).await?)
    }

    async fn slot(&self, drive: &Id) -> Result<Slot, CartridgeError> {
        let slots = self.slots.lock().await;
        let slot = slots.list.iter().find(|slot| slot.id == *drive);
        slot.cloned().ok_or(CartridgeError::Gone)
    }

    /// The volume behind a drive that the TV app shows, if it is still the same one.
    pub async fn volume(&self, drive: &Id) -> Result<Volume, CartridgeError> {
        let volume = self.slot(drive).await?.volume;
        let drives = self.drives.clone();
        let now = blocking(move || drives.list()).await?;
        if !now.contains(&volume) {
            return Err(CartridgeError::Gone);
        }
        Ok(volume)
    }
}

async fn look_at(library: &Mutex<Library>, volume: &Volume) -> Result<Look, LibraryError> {
    let known = library.lock().await.cartridge_on(&volume.id).await?;
    let (path, approved) = (volume.path.clone(), known.clone());
    blocking(move || {
        let manifest = Manifest::read(&path);
        let Some(known) = approved else {
            return match manifest {
                Ok(None) => Look::Plain,
                Ok(Some(_)) => Look::Review(None, "It has not been approved on this computer."),
                Err(_) => Look::Review(None, "Its cartridge.json can't be read."),
            };
        };
        match check(&path, &known.approved) {
            Ok(_) => Look::Ready(known),
            Err(Distrust::Missing) => Look::Review(Some(known), "Its game is not where it was."),
            Err(Distrust::Changed) => {
                Look::Review(Some(known), "It changed since you approved it.")
            }
        }
    })
    .await
}

/// Finds the drive of an approved cartridge, wherever it is connected now, and checks all of it.
pub fn find(drives: &Drives, approved: &Approved) -> Result<PlayTask, Distrust> {
    let here = |volume: &Volume| volume.id == approved.device;
    let mut result = Err(Distrust::Missing);
    for volume in drives.list().into_iter().filter(here) {
        result = check(&volume.path, approved);
        // Reading a large program takes a moment, in which the drive can be swapped.
        if result.is_ok() && drives.list().contains(&volume) {
            return result;
        }
    }
    result.and(Err(Distrust::Missing))
}

fn check(drive: &Path, approved: &Approved) -> Result<PlayTask, Distrust> {
    let manifest = Manifest::read(drive).map_err(|_| Distrust::Changed)?;
    let (_, text) = manifest.ok_or(Distrust::Changed)?;
    let digest = packaging::digest(text.as_slice()).map_err(|_| Distrust::Changed)?;
    let payload: Payload =
        serde_json::from_str(&approved.payload).map_err(|_| Distrust::Changed)?;
    if digest != approved.manifest_digest {
        return Err(Distrust::Changed);
    }
    let task = cartridge_task(drive, &payload).map_err(|error| match error {
        CannotPlay::Missing => Distrust::Missing,
        CannotPlay::Unclear => Distrust::Changed,
    })?;
    match identity(drive, &task) {
        Ok(identity) if identity == approved.identity => Ok(task),
        _ => Err(Distrust::Changed),
    }
}

/// The program's content and everything about how it is started, wherever the drive is.
fn identity(drive: &Path, task: &PlayTask) -> std::io::Result<String> {
    let below = |path: &Path| {
        let path = path.strip_prefix(drive).map_err(std::io::Error::other)?;
        std::io::Result::Ok(path.to_string_lossy().replace('\\', "/"))
    };
    let program = packaging::digest(std::fs::File::open(&task.program)?)?;
    let all = json!([
        below(&task.program)?,
        below(&task.folder)?,
        task.arguments,
        task.is_launcher,
        program
    ]);
    packaging::digest(all.to_string().as_bytes())
}

fn payload_id(payload: &Payload) -> Result<Id, LibraryError> {
    let digest = packaging::digest(payload.path.as_bytes())?;
    let id = Id::try_from(format!("p-{}", &digest[..40]));
    Ok(id.map_err(std::io::Error::other)?)
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, LibraryError> {
    let done = tokio::task::spawn_blocking(work).await;
    Ok(done.map_err(std::io::Error::other)?)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Mutex as Shared;

    use broker::Broker;
    use contracts::{LaunchRequest, LaunchState};
    use library::{Filter, Origin};

    use super::*;
    use crate::ThisComputer;

    struct Room {
        folder: PathBuf,
        connected: Arc<Shared<Vec<Volume>>>,
        library: Arc<Mutex<Library>>,
        cartridges: Cartridges,
        broker: Broker<ThisComputer>,
        profile: Id,
    }

    impl Room {
        async fn new(name: &str) -> Self {
            let name = format!("shelf-play-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            let mut library = Library::open(&folder.join("data")).await.unwrap();
            let profile = library.first_profile().await.unwrap();
            let library = Arc::new(Mutex::new(library));
            let connected = Arc::new(Shared::new(Vec::new()));
            let drives = Drives::new({
                let connected = connected.clone();
                move || connected.lock().unwrap().clone()
            });
            let computer = ThisComputer::new(&folder.join("data"), drives.clone());
            Self {
                broker: Broker::new(library.clone(), computer).await.unwrap(),
                cartridges: Cartridges::new(drives),
                folder,
                connected,
                library,
                profile,
            }
        }

        /// A drive with a GOG game on it, whose program is this test program.
        fn drive(&self, folder: &str) -> PathBuf {
            let drive = self.folder.join(folder);
            fs::create_dir_all(drive.join("Games/Steel")).unwrap();
            let program = drive.join("Games/Steel/steel.bin");
            fs::copy(std::env::current_exe().unwrap(), program).unwrap();
            let info = json!({"gameId": "21", "name": "Steel", "playTasks": [
                {"isPrimary": true, "type": "FileTask", "category": "game", "path": "steel.bin",
                 "arguments": "--exact launcher::tests::plays --ignored"},
            ]});
            fs::write(drive.join("Games/Steel/goggame-21.info"), info.to_string()).unwrap();
            drive
        }

        /// Windows keeps files that are still open, so the library closes first.
        fn leave(self) {
            let folder = self.folder.clone();
            drop(self);
            // Windows may still have the closed library open.
            let _ = fs::remove_dir_all(folder);
        }

        async fn connect(&self, path: Option<&Path>) {
            *self.connected.lock().unwrap() = path
                .map(|path| Volume {
                    id: "volume-1".into(),
                    path: path.into(),
                    name: "Red".into(),
                })
                .into_iter()
                .collect();
            self.cartridges.look(&self.library, false).await.unwrap();
        }

        async fn drives(&self) -> Vec<Drive> {
            let drives = self.cartridges.drives(&self.library, &self.profile, &[]);
            drives.await.unwrap()
        }

        async fn play(&self, key: &str, copy: &CartridgeSummary) -> contracts::LaunchReceipt {
            let request: LaunchRequest = serde_json::from_value(json!({
                "workId": copy.work_id, "sourceId": copy.source_id,
            }))
            .unwrap();
            let asked = self
                .broker
                .launch(&self.profile, key, Origin::Remote, &request);
            asked.await.unwrap().unwrap()
        }

        async fn register(&self) {
            let drive = self.drives().await.remove(0);
            let games = self.cartridges.games(&self.library, &drive.id).await;
            let asked = RegisterCartridge {
                drive_id: drive.id,
                game_id: games.unwrap().remove(0).id,
                work_id: None,
            };
            let done = self.cartridges.register(&self.library, &asked);
            done.await.unwrap();
        }

        async fn titles(&self) -> Vec<(String, bool)> {
            let mut library = self.library.lock().await;
            let page = library.browse(&Filter::default(), None, 100).await;
            let cards = page.unwrap().cards.into_iter();
            cards.map(|card| (card.title, card.available)).collect()
        }
    }

    async fn wait_for(file: &Path) {
        while !file.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // The program that wrote it may still hold it.
        tokio::time::sleep(Duration::from_millis(300)).await;
        fs::remove_file(file).unwrap();
    }

    #[tokio::test]
    async fn a_cartridge_starts_its_game_from_wherever_it_is_connected() {
        let room = Room::new("cartridge").await;
        let first = room.drive("first");
        room.connect(Some(&first)).await;
        assert_eq!(room.drives().await[0].state, DeviceState::Empty);
        assert!(room.titles().await.is_empty(), "nothing was approved");
        room.register().await;
        let ready = room.drives().await.remove(0);
        assert_eq!(ready.state, DeviceState::Ready);
        let copy = ready.cartridge.unwrap();
        assert_eq!(room.play("a", &copy).await.state, LaunchState::Running);
        wait_for(&first.join("Games/Steel/played")).await;

        // EC-5: the drive comes back under another letter.
        room.connect(None).await;
        assert_eq!(room.titles().await, [("Steel".to_owned(), false)]);
        let second = room.folder.join("second");
        fs::rename(&first, &second).unwrap();
        room.connect(Some(&second)).await;
        assert_eq!(room.titles().await, [("Steel".to_owned(), true)]);
        // The library hears of a pulled drive a moment late, and the start still notices.
        room.connected.lock().unwrap().clear();
        let mut library = room.library.lock().await;
        let request = json!({"workId": copy.work_id});
        let request: LaunchRequest = serde_json::from_value(request).unwrap();
        // The last launch has not been settled in this short test.
        library.settle_launches().await.unwrap();
        drop(library);
        let asked = room
            .broker
            .launch(&room.profile, "b", Origin::Remote, &request);
        let receipt = asked.await.unwrap().unwrap();
        assert_eq!(receipt.error_code.as_deref(), Some("COPY_MISSING"));
        assert!(!second.join("Games/Steel/played").exists());
        room.leave();
    }

    /// AC-4
    #[tokio::test]
    async fn a_cartridge_that_changed_starts_nothing() {
        let room = Room::new("changed").await;
        let drive = room.drive("drive");
        room.connect(Some(&drive)).await;
        room.register().await;
        let copy = room.drives().await.remove(0).cartridge.unwrap();
        let manifest = drive.join("cartridge.json");
        let info = drive.join("Games/Steel/goggame-21.info");
        let program = drive.join("Games/Steel/steel.bin");
        for (key, file) in [("a", &manifest), ("b", &info), ("c", &program)] {
            let before = fs::read(file).unwrap();
            let after = match key {
                "b" => String::from_utf8(before.clone())
                    .unwrap()
                    .replace("--ignored", "--include-ignored")
                    .into_bytes(),
                _ => [before.as_slice(), b" "].concat(),
            };
            fs::write(file, after).unwrap();
            // The service has not looked again, so only the check before the start can notice.
            let receipt = room.play(key, &copy).await;
            assert_eq!(receipt.state, LaunchState::Failed, "{key}");
            assert_eq!(receipt.error_code.as_deref(), Some("CARTRIDGE_CHANGED"));
            room.cartridges.look(&room.library, true).await.unwrap();
            let seen = room.drives().await.remove(0);
            assert_eq!(seen.state, DeviceState::NeedsReview);
            assert_eq!(seen.cartridge.as_ref(), Some(&copy), "it is still known");
            assert_eq!(room.titles().await, [("Steel".to_owned(), false)]);
            fs::write(file, before).unwrap();
            room.cartridges.look(&room.library, true).await.unwrap();
            assert_eq!(room.drives().await[0].state, DeviceState::Ready);
        }
        assert!(!drive.join("Games/Steel/played").exists());

        // Approving the changed game again keeps one title.
        let changed = [fs::read(&program).unwrap().as_slice(), b"2"].concat();
        fs::write(&program, changed).unwrap();
        room.cartridges.look(&room.library, true).await.unwrap();
        room.register().await;
        let again = room.drives().await.remove(0);
        assert_eq!(again.state, DeviceState::Ready);
        assert_eq!(again.cartridge.as_ref(), Some(&copy));
        assert_eq!(room.titles().await, [("Steel".to_owned(), true)]);

        let mut library = room.library.lock().await;
        library.revoke_cartridge(&copy.id).await.unwrap();
        drop(library);
        room.cartridges.look(&room.library, true).await.unwrap();
        assert_eq!(room.drives().await[0].state, DeviceState::NeedsReview);
        assert_eq!(room.titles().await, [("Steel".to_owned(), false)]);
        room.leave();
    }

    /// EC-7, and files that no cartridge should have.
    #[tokio::test]
    async fn odd_files_on_a_drive_never_count() {
        let room = Room::new("odd").await;
        let drive = room.drive("drive");
        for text in [
            "{}".to_owned(),
            format!("{{\"schemaVersion\": 1}}{}", " ".repeat(17_000)),
            json!({"schemaVersion": 1, "cartridgeId": "c", "workId": "w", "editionId": "e",
                "payloadId": "p", "program": "Games/Steel/steel.bin"})
            .to_string(),
        ] {
            fs::write(drive.join("cartridge.json"), text).unwrap();
            room.connect(None).await;
            room.connect(Some(&drive)).await;
            let seen = room.drives().await.remove(0);
            assert_eq!(seen.state, DeviceState::NeedsReview);
            assert_eq!(seen.cartridge, None);
        }
        #[cfg(unix)]
        {
            let elsewhere = room.drive("elsewhere");
            fs::remove_dir_all(drive.join("Games/Steel")).unwrap();
            let link = drive.join("Games/Steel");
            std::os::unix::fs::symlink(elsewhere.join("Games/Steel"), link).unwrap();
            let id = room.drives().await.remove(0).id;
            let games = room.cartridges.games(&room.library, &id).await.unwrap();
            assert_eq!(games, []);
        }
        room.leave();
    }
}
