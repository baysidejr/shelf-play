//! The themes installed on this computer.
//!
//! A theme is unpacked and checked in `staging` first, and then moved into place in one step. The
//! last version that is known to work stays, and a version that fails to start twice is set aside.
//! Only one process may use a directory at a time. Nothing here touches the library.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};

use domain::Id;
use packaging::{Kind, MANIFEST, Manifest, PackageError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Starts without a usable screen before a version is set aside.
const MAX_FAILURES: u32 = 2;

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error(transparent)]
    Package(#[from] PackageError),
    #[error("the theme has {} problem(s), the first at {}", .0.len(), .0[0].path)]
    Invalid(Vec<theme_model::Issue>),
    /// From the caller's own check.
    #[error("the theme does not start: {0}")]
    Unhealthy(String),
    #[error("this exact package failed to start before. Install a corrected version")]
    Quarantined,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("the list of installed themes is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
}

/// One installed version of a theme.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: u32,
    /// The SHA-256 of the package.
    pub digest: String,
    /// It showed a usable screen at least once.
    works: bool,
    /// Starts since then without a usable screen.
    failures: u32,
}

impl Release {
    fn directory(&self) -> String {
        // Two packages can have one version, for example after a picture was replaced.
        format!("{}-{}", self.version, &self.digest[..16])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Theme {
    current: Option<Release>,
    /// What to go back to. It has worked.
    known_good: Option<Release>,
    /// Digests of packages that must not start again.
    quarantined: BTreeSet<String>,
}

pub struct Installer {
    root: PathBuf,
    themes: BTreeMap<Id, Theme>,
}

impl Installer {
    /// Opens or creates the store in `root`.
    pub fn open(root: &Path) -> Result<Self, InstallError> {
        fs::create_dir_all(root.join("themes"))?;
        // Anything here is left over from an install that was interrupted.
        remove(&root.join("staging"))?;
        let themes = match fs::read(root.join("themes.json")) {
            Ok(text) => serde_json::from_slice(&text)?,
            Err(error) if error.kind() == ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            root: root.to_owned(),
            themes,
        })
    }

    /// Installs a theme package. `check` gets the directory of the unpacked theme and tries it,
    /// away from the screen. Until everything has passed, the installed themes stay as they were.
    pub fn install(
        &mut self,
        package: &Path,
        check: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(Id, Release), InstallError> {
        let staging = self.root.join("staging");
        remove(&staging)?;
        fs::create_dir_all(&staging)?;
        let result = self.stage_and_promote(package, &staging, check);
        remove(&staging)?;
        result
    }

    fn stage_and_promote(
        &mut self,
        package: &Path,
        staging: &Path,
        check: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(Id, Release), InstallError> {
        // From here on, nobody else can change the bytes that get checked.
        let copy = staging.join("package");
        let mut source = File::open(package)?;
        if source.metadata()?.len() > Kind::Theme.max_package_bytes() {
            return Err(PackageError::Refused {
                file: "package".into(),
                reason: "It is too large.".into(),
            }
            .into());
        }
        std::io::copy(&mut source, &mut File::create(&copy)?)?;
        let digest = packaging::digest(BufReader::new(File::open(&copy)?))?;
        let unpacked = staging.join("theme");
        let theme = packaging::unpack(Kind::Theme, &copy, &unpacked)?;
        let id = Id::try_from(theme.manifest.package_id.as_str())
            .map_err(|error| std::io::Error::new(ErrorKind::InvalidData, error))?;
        let known = self.themes.get(&id).cloned().unwrap_or_default();
        let failed =
            |current: &Release| current.digest == digest && current.failures >= MAX_FAILURES;
        if known.quarantined.contains(&digest) || known.current.as_ref().is_some_and(failed) {
            return Err(InstallError::Quarantined);
        }
        validate(&theme.document, &unpacked)?;
        check(&unpacked).map_err(InstallError::Unhealthy)?;

        if let Some(same) = known.current.filter(|current| current.digest == digest)
            && self.is_usable(&id, &same)
        {
            return Ok((id, same));
        }
        let release = Release {
            version: theme.manifest.package_version,
            digest,
            works: false,
            failures: 0,
        };
        let target = self.directory(&id, &release);
        // Left by an install that never made it into the list, or damaged since.
        remove(&target)?;
        fs::create_dir_all(self.root.join("themes").join(id.as_str()))?;
        fs::rename(&unpacked, &target)?;

        let entry = self.themes.entry(id.clone()).or_default();
        if let Some(old) = entry.current.replace(release.clone())
            && old.works
        {
            entry.known_good = Some(old);
        }
        if entry
            .known_good
            .as_ref()
            .is_some_and(|good| good.digest == release.digest)
        {
            // Going back to it by hand. It proves itself again.
            entry.known_good = None;
        }
        self.save()?;
        self.clean(&id);
        Ok((id, release))
    }

    /// The themes that this version of the player can show.
    pub fn usable(&self) -> BTreeSet<Id> {
        self.themes
            .iter()
            .filter(|(id, theme)| {
                [&theme.current, &theme.known_good]
                    .into_iter()
                    .flatten()
                    .any(|release| self.may_start(id, theme, release))
            })
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// What the owner knows an installed theme by.
    pub fn title(&self, id: &Id) -> Option<String> {
        let theme = self.themes.get(id)?;
        let release = [&theme.current, &theme.known_good]
            .into_iter()
            .flatten()
            .find(|release| self.may_start(id, theme, release))?;
        let text = fs::read(self.directory(id, release).join("theme.json")).ok()?;
        let document: serde_json::Value = serde_json::from_slice(&text).ok()?;
        Some(document["title"].as_str()?.to_owned())
    }

    /// Call this right before showing a theme. Returns the directory to load. The start counts as
    /// failed until `works` is called. After two failures the known-good version takes over, and
    /// if there is none the result is `None`. Then show the built-in recovery screen.
    pub fn start(&mut self, id: &Id) -> Result<Option<PathBuf>, InstallError> {
        let Some(mut theme) = self.themes.get(id).cloned() else {
            return Ok(None);
        };
        if let Some(failed) = theme.current.take_if(|r| r.failures >= MAX_FAILURES) {
            theme.quarantined.insert(failed.digest);
        }
        if !theme
            .current
            .as_ref()
            .is_some_and(|release| self.is_usable(id, release))
        {
            theme.current = theme.known_good.take().filter(|r| self.is_usable(id, r));
        }
        let directory = theme.current.as_mut().map(|release| {
            release.failures += 1;
            self.directory(id, release)
        });
        self.themes.insert(id.clone(), theme);
        // Saved before the theme runs, so that a crash counts too.
        self.save()?;
        self.clean(id);
        Ok(directory)
    }

    /// The theme on screen has drawn a frame and takes input.
    pub fn works(&mut self, id: &Id) -> Result<(), InstallError> {
        if let Some(release) = self
            .themes
            .get_mut(id)
            .and_then(|theme| theme.current.as_mut())
        {
            release.works = true;
            release.failures = 0;
            self.save()?;
        }
        Ok(())
    }

    fn may_start(&self, id: &Id, theme: &Theme, release: &Release) -> bool {
        release.failures < MAX_FAILURES
            && !theme.quarantined.contains(&release.digest)
            && self.is_usable(id, release)
    }

    /// It is still there, and this version of the player supports it.
    fn is_usable(&self, id: &Id, release: &Release) -> bool {
        let manifest = fs::read(self.directory(id, release).join(MANIFEST));
        manifest
            .ok()
            .and_then(|text| serde_json::from_slice::<Manifest>(&text).ok())
            .is_some_and(|manifest| manifest.unsupported().is_none())
    }

    fn directory(&self, id: &Id, release: &Release) -> PathBuf {
        let theme = self.root.join("themes").join(id.as_str());
        theme.join(release.directory())
    }

    /// Replaces the list in one step.
    fn save(&self) -> Result<(), InstallError> {
        let draft = self.root.join("themes.json.tmp");
        let mut file = File::create(&draft)?;
        file.write_all(&serde_json::to_vec_pretty(&self.themes)?)?;
        file.sync_all()?;
        drop(file);
        Ok(fs::rename(draft, self.root.join("themes.json"))?)
    }

    /// Removes versions that nothing refers to. A failure only wastes space.
    fn clean(&self, id: &Id) {
        let Some(theme) = self.themes.get(id) else {
            return;
        };
        let kept: BTreeSet<_> = [&theme.current, &theme.known_good]
            .into_iter()
            .flatten()
            .map(Release::directory)
            .collect();
        let directory = self.root.join("themes").join(id.as_str());
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            if !kept.contains(&*entry.file_name().to_string_lossy()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// The same rules as for an export, because anyone can make a package.
fn validate(document: &Value, directory: &Path) -> Result<(), InstallError> {
    // Warnings block an export, so a package has none.
    let issues = theme_model::validate(document);
    if !issues.is_empty() {
        return Err(InstallError::Invalid(issues));
    }
    let packed: BTreeSet<_> = fs::read_dir(directory.join("assets"))?
        .filter_map(|entry| Some(entry.ok()?.path().file_stem()?.to_str()?.to_owned()))
        .collect();
    let nodes = document["screens"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|screen| screen["nodes"].as_array())
        .flatten();
    for id in nodes.filter_map(|node| node["assetId"].as_str()) {
        if !packed.contains(id) {
            return Err(PackageError::Refused {
                file: "theme.json".into(),
                reason: format!("The picture {id:?} is not in the package."),
            }
            .into());
        }
    }
    Ok(())
}

fn remove(directory: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
