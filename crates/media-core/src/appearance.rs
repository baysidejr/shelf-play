//! Themes and histories that the owner puts in the `inbox` folder, and the theme for each session.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::{Appearance, AppearanceView, ShownTheme, ThemeChoice, ThemeMode, WaitingPackage};
use domain::{Day, Id, Mode, Rotation};
use installer::{InstallError, Installer};
use library::{Library, LibraryError};
use packaging::Kind;

/// The themes that come with the TV app, which finds them by their ID. An installed theme with the
/// same ID takes the place of one.
static BUILT_IN: LazyLock<Vec<ThemeChoice>> = LazyLock::new(|| {
    [
        include_str!("../../../themes/stadia.theme.json"),
        include_str!("../../../themes/xbox-series-style.theme.json"),
        include_str!("../../../themes/switch-style.theme.json"),
        include_str!("../../../themes/big-picture-style.theme.json"),
        include_str!("../../../themes/column.theme.json"),
    ]
    .into_iter()
    .map(|text| {
        let theme: serde_json::Value = serde_json::from_str(text).expect("our own theme");
        ThemeChoice {
            id: Id::try_from(theme["id"].as_str().expect("an ID")).expect("a valid ID"),
            title: theme["title"].as_str().expect("a title").into(),
        }
    })
    .collect()
});

pub struct Themes {
    inbox: PathBuf,
    installer: Mutex<Installer>,
    /// What each profile is looking at. Gone after a restart of this service, and when the TV app
    /// is closed on purpose. After a crash of the TV app it is still here.
    showing: Mutex<HashMap<Id, Id>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error(transparent)]
    Install(#[from] InstallError),
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("that theme is not installed")]
    NotInstalled,
    #[error("a fixed theme has to be named")]
    NotNamed,
}

type Result<T> = std::result::Result<T, ThemeError>;

impl Themes {
    pub fn open(data: &Path) -> Result<Self> {
        let inbox = data.join("inbox");
        std::fs::create_dir_all(&inbox).map_err(InstallError::Io)?;
        Ok(Self {
            inbox,
            installer: Mutex::new(Installer::open(&data.join("appearance"))?),
            showing: Mutex::default(),
        })
    }

    /// The packages in the inbox. A client names one by its digest, never by a path.
    pub fn waiting(&self) -> std::io::Result<Vec<WaitingPackage>> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&self.inbox)? {
            let entry = entry?;
            let path = entry.path();
            let Some(kind) = kind_of(&path) else {
                continue;
            };
            let about = entry.metadata()?;
            if !about.is_file() || about.len() > kind.max_package_bytes() {
                continue;
            }
            found.push(WaitingPackage {
                digest: packaging::digest(BufReader::new(File::open(&path)?))?,
                kind: match kind {
                    Kind::Theme => "theme".into(),
                    Kind::History => "history".into(),
                },
                file: entry.file_name().to_string_lossy().into_owned(),
            });
        }
        found.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(found)
    }

    pub fn waiting_package(&self, digest: &str) -> std::io::Result<Option<(Kind, PathBuf)>> {
        let waiting = self.waiting()?;
        let found = waiting.into_iter().find(|package| package.digest == digest);
        Ok(found.and_then(|package| {
            let path = self.inbox.join(package.file);
            Some((kind_of(&path)?, path))
        }))
    }

    /// Installs a theme. The TV proves that it works when it shows it for the first time.
    pub fn install(&self, package: &Path) -> Result<Id> {
        let (id, _) = self.installer().install(package, |_| Ok(()))?;
        Ok(id)
    }

    /// Makes a newly installed theme the next one to start.
    pub async fn select(&self, library: &mut Library, profile: &Id, theme: Id) -> Result<()> {
        let rotation = match library.rotation(profile).await? {
            Some(mut rotation) if !matches!(rotation.mode, Mode::Fixed(_)) => {
                rotation.pool.insert(theme);
                rotation
            }
            Some(rotation) => Rotation {
                mode: Mode::Fixed(theme),
                ..rotation
            },
            None => Rotation::new(Mode::Fixed(theme), Default::default()),
        };
        library.set_rotation(profile, &rotation).await?;
        self.closed(profile);
        Ok(())
    }

    /// The theme for a TV app that starts now. `None` means the built-in one. The TV app says which
    /// day it is, because it knows the time zone.
    pub async fn start(
        &self,
        library: &mut Library,
        profile: &Id,
        today: Day,
    ) -> Result<Option<ShownTheme>> {
        let before = self.lock_showing().get(profile).cloned();
        let mut kept = library.rotation(profile).await?;
        loop {
            let usable = self.usable();
            let chosen = match (&before, &mut kept) {
                (Some(before), _) if usable.contains(before) => Some(before.clone()),
                (_, Some(rotation)) => {
                    let old = rotation.clone();
                    let chosen = rotation.choose(&usable, today, random);
                    if *rotation != old {
                        library.set_rotation(profile, rotation).await?;
                    }
                    chosen
                }
                _ => None,
            };
            let Some(id) = chosen else {
                self.closed(profile);
                return Ok(None);
            };
            let is_installed = self.installer().usable().contains(&id);
            let directory = if is_installed {
                self.installer().start(&id)?
            } else {
                None
            };
            // A theme that failed twice is set aside here, and then another one gets its turn.
            if directory.is_some() || !is_installed {
                self.lock_showing().insert(profile.clone(), id.clone());
                return Ok(Some(ShownTheme {
                    id,
                    directory: directory.map(|path| path.to_string_lossy().into_owned()),
                }));
            }
        }
    }

    /// The theme is on the screen and takes input.
    pub fn works(&self, theme: &Id) -> Result<()> {
        Ok(self.installer().works(theme)?)
    }

    /// The TV app was closed on purpose or the owner chose a theme, so the next start chooses again.
    pub fn closed(&self, profile: &Id) {
        self.lock_showing().remove(profile);
    }

    pub async fn view(&self, library: &mut Library, profile: &Id) -> Result<AppearanceView> {
        let rotation = library.rotation(profile).await?;
        Ok(AppearanceView {
            appearance: rotation.map(|rotation| {
                let (mode, theme_id) = match rotation.mode {
                    Mode::Fixed(id) => (ThemeMode::Fixed, Some(id)),
                    Mode::Startup => (ThemeMode::Startup, None),
                    Mode::Daily => (ThemeMode::Daily, None),
                    Mode::Weekly => (ThemeMode::Weekly, None),
                };
                Appearance {
                    mode,
                    theme_id,
                    pool: rotation.pool,
                    avoid_repeat: rotation.avoid_repeat,
                }
            }),
            themes: self.choices(),
        })
    }

    fn usable(&self) -> BTreeSet<Id> {
        let mut usable = self.installer().usable();
        usable.extend(BUILT_IN.iter().map(|theme| theme.id.clone()));
        usable
    }

    /// The built-in ones first.
    fn choices(&self) -> Vec<ThemeChoice> {
        let installer = self.installer();
        let mut choices = BUILT_IN.clone();
        for id in installer.usable() {
            let title = installer.title(&id).unwrap_or_else(|| id.to_string());
            match choices.iter_mut().find(|choice| choice.id == id) {
                Some(choice) => choice.title = title,
                None => choices.push(ThemeChoice { id, title }),
            }
        }
        choices
    }

    /// The TV app asks for its theme again after this. What was shown last stays known, so it is not
    /// repeated.
    pub async fn change(
        &self,
        library: &mut Library,
        profile: &Id,
        wanted: Appearance,
    ) -> Result<()> {
        let usable = self.usable();
        let old = library.rotation(profile).await?;
        let mode = match (wanted.mode, wanted.theme_id) {
            (ThemeMode::Fixed, None) => return Err(ThemeError::NotNamed),
            (ThemeMode::Fixed, Some(id)) => Mode::Fixed(id),
            (ThemeMode::Startup, _) => Mode::Startup,
            (ThemeMode::Daily, _) => Mode::Daily,
            (ThemeMode::Weekly, _) => Mode::Weekly,
        };
        // A theme that was in the pool can stay there while it is not installed.
        let known =
            |id: &Id| usable.contains(id) || old.as_ref().is_some_and(|old| old.pool.contains(id));
        let fixed = matches!(&mode, Mode::Fixed(id) if !usable.contains(id));
        if fixed || !wanted.pool.iter().all(known) {
            return Err(ThemeError::NotInstalled);
        }
        let rotation = Rotation {
            pool: wanted.pool,
            avoid_repeat: wanted.avoid_repeat,
            last: old.as_ref().and_then(|old| old.last.clone()),
            // Another mode counts its own days or weeks.
            period: old
                .filter(|old| old.mode == mode)
                .and_then(|old| old.period),
            mode,
        };
        library.set_rotation(profile, &rotation).await?;
        self.closed(profile);
        Ok(())
    }

    fn installer(&self) -> std::sync::MutexGuard<'_, Installer> {
        self.installer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_showing(&self) -> std::sync::MutexGuard<'_, HashMap<Id, Id>> {
        self.showing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn kind_of(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_str()?;
    [Kind::Theme, Kind::History]
        .into_iter()
        .find(|kind| kind.extension().trim_start_matches('.') == extension)
}

/// Good enough to pick a theme.
fn random(below: usize) -> usize {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |time| time.subsec_nanos() as usize / 100) % below
}
