//! Drives for DVDs and Blu-rays, and what is in them.

use std::io;
use std::path::{Path, PathBuf};

/// A drive for discs, also when it is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscDrive {
    /// Such as `/dev/sr0`.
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

/// The disc drives now.
pub fn disc_drives() -> io::Result<Vec<DiscDrive>> {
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

impl DiscDrive {
    /// What `eject` takes.
    pub fn path(&self) -> &Path {
        Path::new(&self.device)
    }
}
