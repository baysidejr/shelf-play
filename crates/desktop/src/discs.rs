//! Drives for DVDs and Blu-rays, and what is in them.

use std::io;
use std::path::{Path, PathBuf};

/// A drive for discs, also when it is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscDrive {
    /// Its letter on Windows, such as `E:`, and its device on Linux.
    pub device: String,
    /// Where the files of the disc are, while there is one.
    pub disc: Option<Disc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disc {
    pub path: PathBuf,
    /// The name that the disc was pressed with. Often only capitals and underscores.
    pub label: String,
}

#[cfg(any(windows, test))]
fn parse(list: &str) -> io::Result<Vec<DiscDrive>> {
    let list: serde_json::Value = serde_json::from_str(list)?;
    let text = |item: &serde_json::Value, name: &str| {
        let text = item[name].as_str().unwrap_or_default();
        text.trim().to_owned()
    };
    Ok(list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| !text(item, "Drive").is_empty())
        .map(|item| {
            let device = text(item, "Drive");
            DiscDrive {
                disc: (item["MediaLoaded"] == true).then(|| Disc {
                    path: format!("{device}\\").into(),
                    label: text(item, "VolumeName"),
                }),
                device,
            }
        })
        .collect())
}

/// Takes about a second, so `DiscWatch` avoids it.
#[cfg(windows)]
fn list() -> io::Result<Vec<DiscDrive>> {
    use std::os::windows::process::CommandExt;

    const NO_WINDOW: u32 = 0x0800_0000;
    /// The service can't close before this is over.
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(10);
    let script = "[Console]::OutputEncoding = [Text.Encoding]::UTF8
        ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_CDROMDrive |
            Select-Object Drive, MediaLoaded, VolumeName)";
    let mut command = std::process::Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    let output = crate::output_within(command.creation_flags(NO_WINDOW), LIMIT)?;
    if !output.status.success() {
        return Err(io::Error::other("Windows could not list the disc drives"));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    parse(text.trim_start_matches('\u{feff}').trim())
}

#[cfg(target_os = "linux")]
fn list() -> io::Result<Vec<DiscDrive>> {
    let mounts = std::fs::read_to_string("/proc/mounts")?;
    let mut drives = Vec::new();
    for entry in std::fs::read_dir("/sys/class/block")? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        let number = name.strip_prefix("sr").unwrap_or_default();
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let device = format!("/dev/{name}");
        let disc = mounts.lines().find_map(|line| {
            let mut parts = line.split(' ');
            (parts.next() == Some(device.as_str())).then_some(())?;
            // The system writes a space in a name this way.
            let path = PathBuf::from(parts.next()?.replace("\\040", " "));
            let label = path.file_name()?.to_string_lossy().into_owned();
            Some(Disc { path, label })
        });
        drives.push(DiscDrive { device, disc });
    }
    drives.sort_by(|a, b| a.device.cmp(&b.device));
    Ok(drives)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn list() -> io::Result<Vec<DiscDrive>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Remembers the disc drives, and notices a disc that comes or goes.
#[derive(Debug, Default)]
pub struct DiscWatch {
    known: Option<Vec<DiscDrive>>,
}

impl DiscWatch {
    /// The drives now. With `again` it also finds a drive that was plugged in since the last time.
    pub fn list(&mut self, again: bool) -> Vec<DiscDrive> {
        let same = !again && self.known.as_ref().is_some_and(|known| !changed(known));
        if !same {
            let found = list().unwrap_or_else(|error| {
                if error.kind() != io::ErrorKind::Unsupported {
                    eprintln!("The disc drives could not be listed: {error}");
                }
                Vec::new()
            });
            self.known = Some(found);
        }
        self.known.clone().unwrap_or_default()
    }
}

#[cfg(windows)]
fn changed(known: &[DiscDrive]) -> bool {
    // An empty drive answers this with an error at once.
    known.iter().any(|drive| {
        let root = format!("{}\\", drive.device);
        Path::new(&root).is_dir() != drive.disc.is_some()
    })
}

/// Looking is as quick as comparing here.
#[cfg(not(windows))]
fn changed(_: &[DiscDrive]) -> bool {
    true
}

impl DiscDrive {
    /// What `eject` takes.
    pub fn path(&self) -> &Path {
        Path::new(&self.device)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_describes_its_drives() {
        let text = r#"[{"Drive":"E:","MediaLoaded":true,"VolumeName":"HARBOR_LIGHTS "},
            {"Drive":"F:","MediaLoaded":false,"VolumeName":null}, {"Drive":null}]"#;
        let drives = parse(text).unwrap();
        assert_eq!(drives.len(), 2);
        let disc = drives[0].disc.clone().unwrap();
        assert_eq!(disc.label, "HARBOR_LIGHTS");
        assert_eq!(disc.path, Path::new("E:\\"));
        assert_eq!(drives[1].disc, None);
        assert_eq!(parse("[]").unwrap(), []);
    }
}
