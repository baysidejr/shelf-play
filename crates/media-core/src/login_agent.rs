//! Opens the TV app at sign-in on macOS, where an app is not installed by `media-center-setup` but dragged into
//! the Applications folder.

use std::fs;
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

const LABEL: &str = "io.github.baysidejr.media-center";

/// The file that macOS reads at sign-in. See `man launchd.plist`.
pub struct LoginAgent {
    /// The service inside the app.
    service: PathBuf,
    file: PathBuf,
}

impl LoginAgent {
    pub fn of_this_program() -> Option<Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let home = PathBuf::from(std::env::var_os("HOME")?);
        Self::of(&std::env::current_exe().ok()?, &home)
    }

    fn of(service: &Path, home: &Path) -> Option<Self> {
        let is_app = service.parent()?.ends_with("Contents/MacOS");
        // These places are gone after a restart: the disk image, and where macOS runs an app from that was
        // not moved out of the downloads.
        let is_kept = !service.starts_with("/Volumes")
            && !service.iter().any(|part| part == "AppTranslocation");
        (is_app && is_kept).then(|| Self {
            service: service.into(),
            file: home
                .join("Library/LaunchAgents")
                .join(format!("{LABEL}.plist")),
        })
    }

    pub fn opens_tv(&self) -> bool {
        self.file.is_file()
    }

    pub fn open_tv(&self, data: &Path, opens: bool) -> Result<()> {
        if !opens {
            return match fs::remove_file(&self.file) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        fs::write(&self.file, self.text(data))
    }

    fn text(&self, data: &Path) -> String {
        let service = in_xml(&self.service);
        let data = in_xml(data);
        // Without the last key, macOS would end a game or film together with the service.
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{service}</string>
		<string>--data</string>
		<string>{data}</string>
		<string>--home</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>AbandonProcessGroup</key>
	<true/>
</dict>
</plist>
"#
        )
    }
}

fn in_xml(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_app_that_stays_can_open_at_sign_in() {
        let home = Path::new("/Users/somebody");
        let is_one = |service: &str| LoginAgent::of(Path::new(service), home).is_some();
        assert!(is_one(
            "/Applications/Media Center.app/Contents/MacOS/media-core"
        ));
        for elsewhere in [
            "/Volumes/Media Center/Media Center.app/Contents/MacOS/media-core",
            "/private/var/folders/x/T/AppTranslocation/1/d/Media Center.app/Contents/MacOS/media-core",
            "/Users/somebody/shelf-play/target/debug/media-core",
        ] {
            assert!(!is_one(elsewhere), "{elsewhere}");
        }
    }

    #[test]
    fn the_choice_can_be_made_and_taken_back() {
        let home = std::env::temp_dir().join(format!("shelf-play-agent-{}", std::process::id()));
        let service = Path::new("/Applications/Games & Films.app/Contents/MacOS/media-core");
        let agent = LoginAgent::of(service, &home).unwrap();
        assert!(!agent.opens_tv());
        agent.open_tv(Path::new("/library"), true).unwrap();
        assert!(agent.opens_tv());
        let text = fs::read_to_string(&agent.file).unwrap();
        assert!(text.contains(
            "<string>/Applications/Games &amp; Films.app/Contents/MacOS/media-core</string>"
        ));
        if cfg!(target_os = "macos") {
            let check = std::process::Command::new("plutil")
                .arg("-lint")
                .arg(&agent.file)
                .status();
            assert!(check.unwrap().success());
        }
        agent.open_tv(Path::new("/library"), false).unwrap();
        agent.open_tv(Path::new("/library"), false).unwrap();
        assert!(!agent.opens_tv());
        fs::remove_dir_all(home).unwrap();
    }
}
