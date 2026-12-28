//! What the start menu shows, and what starts with the computer.

use std::io::Result;
use std::path::Path;

pub trait Shortcuts {
    /// Points everything to these programs. Without a `service`, none starts at sign-in.
    fn point_to(&self, app: &Path, service: Option<&Path>) -> Result<()>;
    fn clear(&self) -> Result<()>;
}

/// The signed-in user's own start menu.
pub struct System;

#[cfg(windows)]
mod windows {
    use std::io::{Error, Result};
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;

    use super::{Shortcuts, System};

    const NO_WINDOW: u32 = 0x0800_0000;
    const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "Media Center";
    /// Takes the paths from variables, so that no name can become a part of the script.
    const LINKS: &str = "$menu = [Environment]::GetFolderPath('Programs')
        $shell = New-Object -ComObject WScript.Shell
        foreach ($one in @(@('Media Center', ''), @('Theme Studio', '-- --studio'))) {
            $link = $shell.CreateShortcut((Join-Path $menu ($one[0] + '.lnk')))
            $link.TargetPath = $env:MEDIA_CENTER_APP
            $link.Arguments = $one[1]
            $link.WorkingDirectory = Split-Path $env:MEDIA_CENTER_APP
            $link.Save()
        }";
    const NO_LINKS: &str = "$menu = [Environment]::GetFolderPath('Programs')
        foreach ($name in 'Media Center', 'Theme Studio') {
            Remove-Item -ErrorAction SilentlyContinue (Join-Path $menu ($name + '.lnk'))
        }";

    fn run(command: &mut Command) -> Result<()> {
        let output = command.creation_flags(NO_WINDOW).output()?;
        if output.status.success() {
            return Ok(());
        }
        Err(Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }

    fn script(text: &str) -> Command {
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command"]);
        command.arg(format!("$ErrorActionPreference = 'Stop'\n{text}"));
        command
    }

    fn not_at_sign_in() -> Result<()> {
        let mut known = Command::new("reg.exe");
        known.args(["query", RUN, "/v", NAME]);
        if known.creation_flags(NO_WINDOW).output()?.status.success() {
            run(Command::new("reg.exe").args(["delete", RUN, "/v", NAME, "/f"]))?;
        }
        Ok(())
    }

    impl Shortcuts for System {
        fn point_to(&self, app: &Path, service: Option<&Path>) -> Result<()> {
            run(script(LINKS).env("MEDIA_CENTER_APP", app))?;
            let Some(service) = service else {
                return not_at_sign_in();
            };
            let value = format!("\"{}\"", service.display());
            run(Command::new("reg.exe")
                .args(["add", RUN, "/v", NAME, "/t", "REG_SZ", "/f", "/d"])
                .arg(value))
        }

        fn clear(&self) -> Result<()> {
            run(&mut script(NO_LINKS))?;
            not_at_sign_in()
        }
    }
}

#[cfg(not(windows))]
mod desktop_files {
    use std::fs;
    use std::io::{Error, ErrorKind, Result};
    use std::path::{Path, PathBuf};

    use super::{Shortcuts, System};

    /// See <https://specifications.freedesktop.org/desktop-entry-spec/latest/>.
    fn entry(name: &str, program: &Path, arguments: &str) -> String {
        let mut path = String::new();
        for letter in program.to_string_lossy().chars() {
            match letter {
                // Once for the quoted argument, and once more for the file's own rules.
                '"' | '`' | '$' | '\\' => path.extend(["\\\\", &letter.to_string()]),
                '%' => path.push_str("%%"),
                other => path.push(other),
            }
        }
        format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{path}\"{arguments}\nCategories=AudioVideo;\n"
        )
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
        fn point_to(&self, app: &Path, service: Option<&Path>) -> Result<()> {
            let [menu, studio, start] = files()?;
            let write = |file: &Path, text: String| {
                fs::create_dir_all(file.parent().unwrap_or(Path::new("")))?;
                fs::write(file, text)
            };
            write(&menu, entry("Media Center", app, ""))?;
            write(&studio, entry("Theme Studio", app, " -- --studio"))?;
            match service {
                Some(service) => write(&start, entry("Media Center service", service, "")),
                None => delete(&start),
            }
        }

        fn clear(&self) -> Result<()> {
            files()?.iter().try_for_each(|file| delete(file))
        }
    }
}
