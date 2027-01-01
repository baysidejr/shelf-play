//! Opens drives that somebody plugs into our own system, and discs that somebody puts in. No desktop does it there.

use std::collections::HashSet;
use std::io::Result;
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::connections::{Connections, last_line};
use crate::log::Log;

/// Often enough for somebody who waits for a game.
const LOOK_AGAIN: Duration = Duration::from_secs(1);
const LIMIT: Duration = Duration::from_secs(30);
/// What games and films come on.
const KINDS: [&str; 6] = ["vfat", "exfat", "ntfs", "ext4", "btrfs", "xfs"];
const DISCS: [&str; 2] = ["iso9660", "udf"];

#[derive(Deserialize)]
struct Listing {
    blockdevices: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    path: String,
    fstype: Option<String>,
    /// Tells one disc from the next in the same drive.
    uuid: Option<String>,
    /// Says whether it is made to be unplugged. Not every dock for SSDs does.
    hotplug: bool,
    mountpoints: Vec<Option<String>>,
}

#[derive(Default)]
pub struct Plugs {
    /// What was there the last time. An ejected drive stays there until somebody pulls it out.
    seen: HashSet<(String, Option<String>)>,
    has_looked: bool,
}

impl Plugs {
    /// Opens what is new, and returns what would not open.
    fn look(&mut self, tools: &Connections) -> Result<Vec<std::io::Error>> {
        let columns = [
            "--json",
            "--list",
            "--output",
            "PATH,FSTYPE,UUID,HOTPLUG,MOUNTPOINTS",
        ];
        let all = tools.run("lsblk", &columns, LIMIT)?;
        // One line, so that what comes before it doesn't matter.
        let all: Listing = serde_json::from_str(last_line(&all.replace('\n', " ")))?;
        let mut here = HashSet::new();
        let mut problems = Vec::new();
        for device in all.blockdevices {
            // A disc drive without a disc stays there, and has nothing to open.
            let Some(kind) = device.fstype else { continue };
            let this = (device.path, device.uuid);
            let is_new = !self.seen.contains(&this);
            let is_closed = device.mountpoints.iter().flatten().next().is_none();
            let is_disc = this.0.starts_with("/dev/sr");
            let fits = if is_disc { &DISCS[..] } else { &KINDS }.contains(&&*kind);
            // A drive inside the computer can hold another system, which nobody asked to touch.
            if is_new && is_closed && fits && (is_disc || device.hotplug || self.has_looked) {
                let open = ["mount", "--no-user-interaction", "--block-device", &this.0];
                problems.extend(tools.run("udisksctl", &open, LIMIT).err());
            }
            here.insert(this);
        }
        self.seen = here;
        self.has_looked = true;
        Ok(problems)
    }

    /// Runs for as long as the service does.
    pub async fn watch(mut self, tools: Connections, log: &Log) {
        let mut before = None;
        loop {
            let now = Some(what_is_there());
            if now != before {
                before = now;
                // The system first has to find out what is on it.
                tokio::time::sleep(LOOK_AGAIN).await;
                let (tools, mut plugs) = (tools.clone(), std::mem::take(&mut self));
                let done = tokio::task::spawn_blocking(move || (plugs.look(&tools), plugs)).await;
                match done {
                    Ok((Ok(problems), plugs)) => {
                        self = plugs;
                        for problem in problems {
                            log.problem("a drive", &problem);
                        }
                    }
                    Ok((Err(problem), plugs)) => {
                        self = plugs;
                        log.problem("the drives", &problem);
                    }
                    Err(problem) => log.problem("the drives", &problem),
                }
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// Changes with every drive and disc. All of it is in memory, so no drive has to wake up.
fn what_is_there() -> (Option<String>, Vec<Option<SystemTime>>) {
    let partitions = std::fs::read_to_string("/proc/partitions").ok();
    // The system writes here what it knows about a disc drive, again for each disc.
    let discs = (0..4)
        .map(|drive| {
            let notes = std::fs::metadata(format!("/run/udev/data/b11:{drive}"));
            notes.and_then(|notes| notes.modified()).ok()
        })
        .collect();
    (partitions, discs)
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsString;

    use super::*;

    #[test]
    fn it_opens_what_somebody_plugs_in() {
        let room = std::env::temp_dir().join(format!("plugs-{}", std::process::id()));
        std::fs::create_dir_all(&room).unwrap();
        let (list, notes) = (room.join("list"), room.join("notes"));
        let script = "if [ $1 = lsblk ]; then cat \"$0/list\"; else echo \"$*\" >>\"$0/notes\"; fi";
        let through = ["sh", "-c", script, room.to_str().unwrap()].map(OsString::from);
        let tools = Connections::new(through.into());
        let device = |path: &str, kind: &str, hotplug: bool, place: &str| {
            let uuid = if kind == "null" { "null" } else { r#""1""# };
            format!(
                r#"{{"path": "{path}", "fstype": {kind}, "uuid": {uuid}, "hotplug": {hotplug}, "mountpoints": [{place}]}}"#
            )
        };
        let no_disc = device("/dev/sr0", "null", true, "null");
        let disc = device("/dev/sr0", r#""udf""#, true, "null");
        let next_disc = disc.replace(r#""1""#, r#""2""#);
        let system = device("/dev/sda3", r#""btrfs""#, false, r#""/var""#);
        let windows = device("/dev/sdb1", r#""ntfs""#, false, "null");
        let stick = device("/dev/sdc1", r#""exfat""#, true, "null");
        let empty = device("/dev/sdc", "null", true, "null");
        let dock = device("/dev/sdd1", r#""ext4""#, false, "null");
        let mut plugs = Plugs::default();
        let mut look = |devices: &[&String]| {
            let devices: Vec<&str> = devices.iter().map(|one| one.as_str()).collect();
            let text = format!("{{\n\"blockdevices\": [{}]}}", devices.join(",\n"));
            std::fs::write(&list, text).unwrap();
            let _ = std::fs::remove_file(&notes);
            assert!(plugs.look(&tools).unwrap().is_empty());
            let asked = std::fs::read_to_string(&notes).unwrap_or_default();
            let asked = asked.lines().filter_map(|line| line.rsplit(' ').next());
            asked.map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(look(&[&system, &windows, &stick, &empty]), ["/dev/sdc1"]);
        // Somebody ejected the stick, and put another drive into the dock.
        assert_eq!(look(&[&system, &windows, &stick, &dock]), ["/dev/sdd1"]);
        assert!(look(&[&system, &windows]).is_empty());
        assert_eq!(look(&[&system, &windows, &stick]), ["/dev/sdc1"]);
        assert!(look(&[&system, &no_disc]).is_empty());
        assert_eq!(look(&[&system, &disc]), ["/dev/sr0"]);
        assert!(look(&[&system, &disc]).is_empty());
        assert_eq!(look(&[&system, &next_disc]), ["/dev/sr0"]);
        let _ = std::fs::remove_dir_all(&room);
    }
}
