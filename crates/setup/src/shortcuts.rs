//! What the start menu shows, and what starts with the computer.

use std::io::Result;
use std::path::Path;

/// What starts at sign-in.
#[derive(Clone, Copy, Debug)]
pub struct Start<'a> {
    pub service: &'a Path,
    /// Whether the service opens the TV app then.
    pub opens_tv: bool,
}

pub trait Shortcuts {
    /// Points everything to these programs. Without a `start`, nothing starts at sign-in.
    fn point_to(&self, app: &Path, start: Option<Start>) -> Result<()>;
    fn clear(&self) -> Result<()>;
}

/// The signed-in user's own start menu.
pub struct System;

mod desktop_files {
    use std::fs;
    use std::io::{Error, ErrorKind, Result};
    use std::path::{Path, PathBuf};

    use super::{Shortcuts, Start, System};

    /// See <https://specifications.freedesktop.org/desktop-entry-spec/latest/>.
    fn entry(name: &str, program: &Path, arguments: &str, icon: &str) -> String {
        let mut path = String::new();
        for letter in program.to_string_lossy().chars() {
            match letter {
                // Once for the quoted argument, and once more for the file's own rules.
                '"' | '`' | '$' | '\\' => path.extend(["\\\\", &letter.to_string()]),
                '%' => path.push_str("%%"),
                other => path.push(other),
            }
        }
        let mut text = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{path}\"{arguments}\nCategories=AudioVideo;\n"
        );
        let icon = program.with_file_name("icons").join(icon);
        // The version before may be one without icons of its own.
        if icon.is_file() {
            let icon = icon.to_string_lossy().replace('\\', "\\\\");
            text.push_str(&format!("Icon={icon}\n"));
        }
        text
    }

    fn folder(variable: &str, usual: &str) -> Result<PathBuf> {
        let named = |name| std::env::var_os(name).map(PathBuf::from);
        let found = named(variable).or_else(|| Some(named("HOME")?.join(usual)));
        found.ok_or_else(|| Error::other("HOME is not set"))
    }

    fn files() -> Result<[PathBuf; 3]> {
        let menu = folder("XDG_DATA_HOME", ".local/share")?.join("applications");
        let start = folder("XDG_CONFIG_HOME", ".config")?.join("autostart");
        Ok([
            menu.join("media-center.desktop"),
            menu.join("media-center-studio.desktop"),
            start.join("media-center.desktop"),
        ])
    }

    fn delete(file: &Path) -> Result<()> {
        match fs::remove_file(file) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    impl Shortcuts for System {
        fn point_to(&self, app: &Path, start: Option<Start>) -> Result<()> {
            let [menu, studio, autostart] = files()?;
            let write = |file: &Path, text: String| {
                fs::create_dir_all(file.parent().unwrap_or(Path::new("")))?;
                fs::write(file, text)
            };
            write(&menu, entry("Media Center", app, "", "media-center.png"))?;
            write(
                &studio,
                entry("Theme Studio", app, " -- --studio", "theme-studio.png"),
            )?;
            match start {
                Some(start) => {
                    let argument = if start.opens_tv { " --home" } else { "" };
                    let name = "Media Center service";
                    let text = entry(name, start.service, argument, "media-center.png");
                    write(&autostart, text)
                }
                None => delete(&autostart),
            }
        }

        fn clear(&self) -> Result<()> {
            files()?.iter().try_for_each(|file| delete(file))
        }
    }
}
