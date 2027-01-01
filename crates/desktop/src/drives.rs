//! The drives that are connected, and letting go of them.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use sysinfo::{DiskRefreshKind, Disks};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// Stays the same when the drive gets another letter or folder.
    pub id: String,
    pub path: PathBuf,
    /// What the owner calls it.
    pub name: String,
}

/// Drives with a file system that can be told apart again later. Leaves out the one with the system.
pub fn volumes() -> Vec<Volume> {
    let disks = match Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing()) {
        Ok(disks) => disks,
        Err(error) => {
            eprintln!("The drives could not be listed: {error}");
            return Vec::new();
        }
    };
    // Our own system has parts of its drive in many places.
    let system: Vec<&OsStr> = disks
        .iter()
        .filter(|disk| is_system(disk.mount_point()))
        .map(|disk| disk.name())
        .collect();
    disks
        .iter()
        .filter(|disk| cfg!(windows) || !system.contains(&disk.name()))
        .filter(|disk| !is_system(disk.mount_point()))
        .filter_map(|disk| {
            let path = disk.mount_point();
            Some(Volume {
                id: identity(disk)?,
                path: path.to_owned(),
                name: name(disk.name().to_string_lossy().trim(), path),
            })
        })
        .collect()
}

#[cfg(windows)]
fn identity(disk: &sysinfo::Disk) -> Option<String> {
    // The serial number that formatting gave it.
    disk.id().map(|id| format!("volume-{id:08x}"))
}

/// The system's own number for it changes with every connection, so this looks for the lasting one.
#[cfg(target_os = "linux")]
fn identity(disk: &sysinfo::Disk) -> Option<String> {
    let device = Path::new(disk.name()).canonicalize().ok()?;
    std::fs::read_dir("/dev/disk/by-uuid")
        .ok()?
        .flatten()
        .find(|link| link.path().canonicalize().is_ok_and(|path| path == device))
        .map(|link| format!("volume-{}", link.file_name().to_string_lossy()))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn identity(_: &sysinfo::Disk) -> Option<String> {
    None
}

fn is_system(path: &Path) -> bool {
    if cfg!(windows) {
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        path.starts_with(format!("{system}\\"))
    } else {
        let parts = ["/boot", "/etc", "/usr", "/sysroot"];
        let whole = ["/", "/var", "/home", "/var/home"];
        parts.iter().any(|part| path.starts_with(part)) || whole.iter().any(|one| path == *one)
    }
}

fn name(label: &str, path: &Path) -> String {
    if cfg!(windows) {
        let letter = path.to_string_lossy();
        let letter = letter.trim_end_matches('\\');
        return match label {
            "" => letter.to_owned(),
            _ => format!("{label} ({letter})"),
        };
    }
    let folder = path.file_name().unwrap_or(path.as_os_str());
    folder.to_string_lossy().into_owned()
}

/// How much fits on the drive that a folder is on. `None` when the system does not say.
pub fn free_space(folder: &Path) -> Option<u64> {
    let folder = folder.canonicalize().ok()?;
    let real = DiskRefreshKind::nothing().with_storage();
    let disks = Disks::new_with_refreshed_list_specifics(real).ok()?;
    disks
        .iter()
        .filter_map(|disk| {
            let mount = disk.mount_point().canonicalize().ok()?;
            Some((mount, disk.available_space()))
        })
        .filter(|(mount, _)| folder.starts_with(mount))
        .max_by_key(|(mount, _)| mount.components().count())
        .map(|(_, free)| free)
}

/// A disc drive takes a few seconds to open. The service can't close before this is over.
const LIMIT: Duration = Duration::from_secs(12);

/// Asks the system to let go of a drive, or to open the tray of a disc drive. The system refuses while a
/// program uses it, and on Windows it says so only by leaving the drive where it is.
pub fn eject(path: &Path) -> io::Result<()> {
    let mut command = if cfg!(windows) {
        // The same as Eject in Explorer.
        let script = "$drive = (New-Object -ComObject Shell.Application).Namespace(17).ParseName($env:SHELF_PLAY_DRIVE)
            if (-not $drive) { exit 1 }
            $drive.InvokeVerb('Eject')
            Start-Sleep -Seconds 3";
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        command.env("SHELF_PLAY_DRIVE", path);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        command
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("diskutil");
        command.arg("eject").arg(path);
        command
    } else if path.starts_with("/run/media") {
        // Whoever opened it there may also close it without being the administrator.
        let device = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing())
            .ok()
            .and_then(|disks| {
                let disk = disks.iter().find(|disk| disk.mount_point() == path)?;
                Some(disk.name().to_owned())
            })
            .ok_or(io::ErrorKind::NotFound)?;
        let mut command = Command::new("udisksctl");
        command.args(["unmount", "--no-user-interaction", "--block-device"]);
        command.arg(device);
        command
    } else {
        let mut command = Command::new("eject");
        command.arg(path);
        command
    };
    if crate::output_within(&mut command, LIMIT)?.status.success() {
        Ok(())
    } else {
        Err(io::Error::other("the system did not let go of the drive"))
    }
}
