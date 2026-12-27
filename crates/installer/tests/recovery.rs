//! Themes come and go, some of them broken, and the TV always has something to show.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use domain::{Day, Id, Mode, Rotation};
use installer::{InstallError, Installer, Release};
use packaging::{Asset, Kind};
use serde_json::{Value, json};

struct Shelf {
    root: PathBuf,
}

impl Shelf {
    fn new(name: &str) -> Self {
        let root =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        // Only there to notice if it changes.
        fs::write(root.join("library.db"), "works and tags").unwrap();
        Self { root }
    }

    /// Opens the store again, as each start of the player does.
    fn installer(&self) -> Installer {
        Installer::open(&self.root.join("store")).unwrap()
    }

    fn package(&self, id: &str, version: u32, edit: impl Fn(&mut Value)) -> PathBuf {
        let path = self.root.join(format!("{id}-{version}.mctheme"));
        let mut theme = sample("themes/stadia.theme.json");
        theme["title"] = format!("{id} {version}").into();
        edit(&mut theme);
        let art = Asset {
            name: "orbit.webp".into(),
            path: root().join("fixtures/art/orbit-art.webp"),
        };
        let file = File::create(&path).unwrap();
        packaging::write(Kind::Theme, id, version, &theme, &[art], file).unwrap();
        path
    }

    fn install(&self, id: &str, version: u32) -> Release {
        let package = self.package(id, version, |_| {});
        let (_, release) = self.installer().install(&package, healthy).unwrap();
        release
    }

    /// Starts a theme and returns its title, or `None` for the recovery screen.
    fn start(&self, id: &str, works: bool) -> Option<String> {
        let mut installer = self.installer();
        let directory = installer.start(&self::id(id)).unwrap()?;
        if works {
            installer.works(&self::id(id)).unwrap();
        }
        let theme = fs::read_to_string(directory.join("theme.json")).unwrap();
        assert!(directory.join("assets/orbit.webp").is_file());
        let theme: Value = serde_json::from_str(&theme).unwrap();
        Some(theme["title"].as_str().unwrap().to_owned())
    }

    fn versions_on_disk(&self, id: &str) -> usize {
        let directory = self.root.join("store/themes").join(id);
        fs::read_dir(directory).unwrap().count()
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let library = fs::read_to_string(self.root.join("library.db")).unwrap();
            assert_eq!(library, "works and tags");
            fs::remove_dir_all(&self.root).unwrap();
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sample(path: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(root().join(path)).unwrap()).unwrap()
}

fn id(name: &str) -> Id {
    name.try_into().unwrap()
}

fn healthy(theme: &Path) -> Result<(), String> {
    assert!(theme.join("theme.json").is_file());
    Ok(())
}

/// AC-12
#[test]
fn a_theme_that_fails_twice_gives_way_to_the_last_good_one() {
    let shelf = Shelf::new("fallback");
    shelf.install("stadia", 1);
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 1"));

    let invalid = shelf.root.join("invalid.mctheme");
    fs::write(&invalid, "not a theme").unwrap();
    let refused = shelf.installer().install(&invalid, healthy);
    assert!(matches!(refused, Err(InstallError::Package(_))));
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 1"));

    let broken = shelf.package("stadia", 2, |_| {});
    shelf.installer().install(&broken, healthy).unwrap();
    assert_eq!(shelf.versions_on_disk("stadia"), 2);
    for _ in 0..2 {
        assert_eq!(shelf.start("stadia", false).as_deref(), Some("stadia 2"));
    }
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 1"));
    assert_eq!(shelf.versions_on_disk("stadia"), 1);
    let again = shelf.installer().install(&broken, healthy);
    assert!(matches!(again, Err(InstallError::Quarantined)));

    // A corrected version with the same number is a different package.
    let corrected = shelf.package("stadia", 2, |theme| theme["title"] = "Corrected".into());
    shelf.installer().install(&corrected, healthy).unwrap();
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("Corrected"));
}

/// AC-12
#[test]
fn without_a_good_version_the_recovery_screen_shows() {
    let shelf = Shelf::new("recovery");
    assert_eq!(shelf.start("stadia", true), None);
    shelf.install("stadia", 1);
    for _ in 0..2 {
        assert!(shelf.installer().usable().contains(&id("stadia")));
        assert!(shelf.start("stadia", false).is_some());
    }
    assert!(shelf.installer().usable().is_empty());
    assert_eq!(shelf.start("stadia", false), None);
    shelf.install("stadia", 2);
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 2"));
}

#[test]
fn one_failure_is_forgiven() {
    let shelf = Shelf::new("forgiven");
    shelf.install("stadia", 1);
    for works in [false, true, false, true, false] {
        assert_eq!(shelf.start("stadia", works).as_deref(), Some("stadia 1"));
    }
}

#[test]
fn a_refused_theme_changes_nothing() {
    let shelf = Shelf::new("refused");
    shelf.install("stadia", 1);
    let list = fs::read(shelf.root.join("store/themes.json")).unwrap();

    let unhealthy = shelf.package("stadia", 2, |_| {});
    let result = shelf
        .installer()
        .install(&unhealthy, |_| Err("nothing takes focus".into()));
    assert!(matches!(result, Err(InstallError::Unhealthy(_))));

    // A package can be made without Studio, so its document is checked again.
    let off_page = shelf.package("stadia", 3, |theme| {
        theme["screens"][0]["nodes"][0]["rect"] = json!([1900, 0, 100, 100]);
    });
    let result = shelf.installer().install(&off_page, healthy);
    assert!(matches!(result, Err(InstallError::Invalid(_))));

    let no_picture = shelf.package("stadia", 4, |theme| {
        let nodes = theme["screens"][0]["nodes"].as_array_mut().unwrap();
        let art = nodes.iter_mut().find(|node| node["id"] == "art").unwrap();
        art.as_object_mut().unwrap().remove("bind");
        art["assetId"] = "lantern".into();
    });
    let result = shelf.installer().install(&no_picture, healthy);
    assert!(result.unwrap_err().to_string().contains("lantern"));

    assert_eq!(
        fs::read(shelf.root.join("store/themes.json")).unwrap(),
        list
    );
    assert_eq!(shelf.versions_on_disk("stadia"), 1);
    assert!(!shelf.root.join("store/staging").exists());
}

#[test]
fn damage_and_repeats_are_harmless() {
    let shelf = Shelf::new("damage");
    let first = shelf.install("stadia", 1);
    assert_eq!(shelf.install("stadia", 1), first);
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 1"));
    shelf.install("stadia", 2);
    // An interrupted install leaves staging behind, and someone deletes the newest version.
    fs::create_dir_all(shelf.root.join("store/staging/theme")).unwrap();
    for entry in fs::read_dir(shelf.root.join("store/themes/stadia")).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("2-")
        {
            fs::remove_dir_all(path).unwrap();
        }
    }
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 1"));
    assert!(!shelf.root.join("store/staging").exists());
    shelf.install("stadia", 2);
    assert_eq!(shelf.start("stadia", true).as_deref(), Some("stadia 2"));
}

/// AC-11 with real packages: rotation skips a theme once it has been set aside.
#[test]
fn rotation_only_offers_themes_that_can_start() {
    let shelf = Shelf::new("rotation");
    shelf.install("column", 1);
    shelf.install("stadia", 1);
    let pool: BTreeSet<_> = [id("column"), id("stadia"), id("not-installed")].into();
    let mut rotation = Rotation::new(Mode::Daily, pool);
    let today = Day::new(2026, 12, 27).unwrap();
    let mut choose = || rotation.choose(&shelf.installer().usable(), today, |_| 0);

    assert_eq!(choose(), Some(id("column")));
    for _ in 0..2 {
        assert_eq!(choose(), Some(id("column")), "it lasts all day");
        shelf.start("column", false);
    }
    assert_eq!(choose(), Some(id("stadia")));
    for _ in 0..2 {
        shelf.start("stadia", false);
    }
    assert_eq!(choose(), None);
}
