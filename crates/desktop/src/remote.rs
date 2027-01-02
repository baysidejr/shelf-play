//! The green button of a Media Center remote on Linux. Its receiver looks like a keyboard there, and the window
//! in front gets its keys. So this reads the receiver itself, which our own system allows.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Part of the name of every receiver that the kernel knows for these remotes.
const RECEIVER: &str = "eHome Infrared";
/// Often enough for somebody who just plugged it in. The names are in memory.
const LOOK_AGAIN: Duration = Duration::from_secs(3);
/// From the kernel's `input-event-codes.h`.
const KEY: u16 = 1;
const GREEN_BUTTON: u16 = 226;
/// The time takes two long numbers, then come the kind, the key and the state.
const TIME: usize = 2 * size_of::<std::ffi::c_long>();
const EVENT: usize = TIME + 8;

/// Calls `pressed` for each press, for as long as this program runs.
pub fn watch(pressed: impl Fn() + Send + Sync + 'static) {
    let pressed = Arc::new(pressed);
    let open = Arc::new(Mutex::new(HashSet::new()));
    std::thread::spawn(move || {
        loop {
            for device in receivers(Path::new("/sys/class/input")) {
                // Without the right to read it, the next look may have it.
                let is_new = open.lock().is_ok_and(|open| !open.contains(&device));
                if let (true, Ok(file)) = (is_new, File::open(&device)) {
                    let (pressed, open) = (pressed.clone(), open.clone());
                    let _ = open.lock().map(|mut open| open.insert(device.clone()));
                    std::thread::spawn(move || {
                        listen(file, &*pressed);
                        let _ = open.lock().map(|mut open| open.remove(&device));
                    });
                }
            }
            std::thread::sleep(LOOK_AGAIN);
        }
    });
}

fn receivers(all: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(all).into_iter().flatten().flatten();
    entries
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("event"))
        .filter(|entry| {
            let name = std::fs::read_to_string(entry.path().join("device/name"));
            name.is_ok_and(|name| name.contains(RECEIVER))
        })
        .map(|entry| Path::new("/dev/input").join(entry.file_name()))
        .collect()
}

/// Ends when somebody unplugs the receiver.
fn listen(mut events: impl Read, pressed: &dyn Fn()) {
    let mut event = [0; EVENT];
    while events.read_exact(&mut event).is_ok() {
        let part = |at: usize| u16::from_ne_bytes([event[TIME + at], event[TIME + at + 1]]);
        // A button that somebody holds repeats with another state.
        let is_press = event[TIME + 4..] == 1_i32.to_ne_bytes();
        if part(0) == KEY && part(2) == GREEN_BUTTON && is_press {
            pressed();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn only_a_press_of_the_green_button_counts() {
        let event = |kind: u16, key: u16, state: i32| {
            let mut bytes = vec![7; TIME];
            bytes.extend(kind.to_ne_bytes());
            bytes.extend(key.to_ne_bytes());
            bytes.extend(state.to_ne_bytes());
            bytes
        };
        let events = [
            event(KEY, GREEN_BUTTON, 1),
            event(0, 0, 0),
            event(KEY, GREEN_BUTTON, 2),
            event(KEY, GREEN_BUTTON, 0),
            event(KEY, 103, 1),
            event(KEY, GREEN_BUTTON, 1),
        ];
        let count = Cell::new(0);
        listen(events.concat().as_slice(), &|| count.set(count.get() + 1));
        assert_eq!(count.get(), 2);
    }

    #[test]
    fn it_finds_the_receiver_by_its_name() {
        let all = std::env::temp_dir().join(format!("receivers-{}", std::process::id()));
        for (place, name) in [
            ("event3", "AT Translated Set 2 keyboard"),
            (
                "event12",
                "Media Center Ed. eHome Infrared Remote Transceiver (0471:0815)",
            ),
            (
                "input12",
                "Media Center Ed. eHome Infrared Remote Transceiver (0471:0815)",
            ),
        ] {
            std::fs::create_dir_all(all.join(place).join("device")).unwrap();
            std::fs::write(all.join(place).join("device/name"), name).unwrap();
        }
        assert_eq!(receivers(&all), [Path::new("/dev/input/event12")]);
        std::fs::remove_dir_all(all).unwrap();
    }
}
