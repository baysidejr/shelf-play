//! An optional display on the front of the computer: a small board on USB that shows what plays, or the
//! time. `docs/display.md` has its messages, for somebody who builds one.
//!
//! A thread of its own talks to the board, and nothing ever waits for that thread. Launches don't know
//! about it. It only reads what they wrote down.

use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex as Shared, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use contracts::LaunchState;
use domain::Id;
use library::Library;
use serde::Deserialize;
use serialport::SerialPortType;
use tokio::sync::{Mutex, Notify};

use crate::log::Log;

/// An Arduino Micro. The two makers have numbers of their own.
const MICRO: [UsbId; 2] = [UsbId(0x2A03, 0x8037), UsbId(0x2341, 0x8037)];
/// Never 1200, which tells a Micro to wait for a new program.
const BAUD: u32 = 115_200;
const QUESTION: &str = "?\n";
const ANSWER: &str = "HPDEC 1";
const LONGEST_TITLE: usize = 60;
/// No answer of a display is this long.
const LONGEST_ANSWER: usize = 256;
/// The TV app says that it is in use after this time in front. `IN_USE_SECONDS` in `godot/tv/live.gd`.
const IN_FRONT: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
struct Pace {
    /// One read or write takes no longer.
    step: Duration,
    /// How long one question waits for its answer.
    ask: Duration,
    /// Some boards start again when their port opens, and need a moment.
    hello: Duration,
    /// The board goes back to its own text after 15 seconds of silence.
    repeat: Duration,
    try_again: Duration,
    /// Another device with the same USB ID is left alone for this long.
    leave_alone: Duration,
}

const PACE: Pace = Pace {
    step: Duration::from_millis(250),
    ask: Duration::from_secs(1),
    hello: Duration::from_secs(4),
    repeat: Duration::from_secs(5),
    try_again: Duration::from_secs(10),
    leave_alone: Duration::from_secs(60),
};

/// Who made a USB device, and which one it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbId(pub u16, pub u16);

impl UsbId {
    fn read(text: &str) -> Option<Self> {
        let number = |text: &str| {
            let is_number = text.len() == 4 && text.chars().all(|one| one.is_ascii_hexdigit());
            is_number.then(|| u16::from_str_radix(text, 16).ok())?
        };
        let (maker, device) = text.split_once(':')?;
        Some(Self(number(maker)?, number(device)?))
    }
}

/// In `display.json`, for boards other than an Arduino Micro.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    /// Such as `2341:0043`.
    usb: Vec<String>,
}

/// The IDs of all boards that may be asked.
fn boards(data: &Path) -> io::Result<Vec<UsbId>> {
    let mut boards = MICRO.to_vec();
    let text = match std::fs::read(data.join("display.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(boards),
        text => text?,
    };
    for text in serde_json::from_slice::<Settings>(&text)?.usb {
        boards.push(UsbId::read(&text).ok_or(ErrorKind::InvalidData)?);
    }
    Ok(boards)
}

trait Port: Read + Write + Send {}
impl<T: Read + Write + Send> Port for T {}

type Listing = dyn Fn() -> io::Result<Vec<(UsbId, String)>> + Send + Sync;
/// Opens the port with this name. The time is the longest that one read or write may take.
type Opening = dyn Fn(&str, Duration) -> io::Result<Box<dyn Port>> + Send + Sync;

/// Where USB ports come from. Tests bring their own.
#[derive(Clone)]
pub struct DisplayPorts {
    list: Arc<Listing>,
    open: Arc<Opening>,
}

impl DisplayPorts {
    /// For tests, on a computer that may have a real display.
    pub fn nobody() -> Self {
        Self {
            list: Arc::new(|| Ok(Vec::new())),
            open: Arc::new(|_, _| Err(ErrorKind::NotFound.into())),
        }
    }
}

impl Default for DisplayPorts {
    fn default() -> Self {
        Self {
            list: Arc::new(usb_ports),
            open: Arc::new(|name, step| {
                let port = serialport::new(name, BAUD).timeout(step);
                // The board only talks to a program that says it is ready.
                Ok(Box::new(port.dtr_on_open(true).open()?))
            }),
        }
    }
}

impl fmt::Debug for DisplayPorts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DisplayPorts")
    }
}

fn usb_ports() -> io::Result<Vec<(UsbId, String)>> {
    let ports = serialport::available_ports()?.into_iter();
    let ports = ports.filter_map(|port| match port.port_type {
        // macOS lists each port twice, and this one is for calls that come in.
        _ if port.port_name.starts_with("/dev/tty.") => None,
        SerialPortType::UsbPort(usb) => Some((UsbId(usb.vid, usb.pid), port.port_name)),
        _ => None,
    });
    Ok(ports.collect())
}

/// What the thread should do now. Only the newest wish counts, however long the board takes.
#[derive(Default)]
struct Wanted {
    /// The boards to look for. `None` while the owner wants no display.
    boards: Option<Vec<UsbId>>,
    /// `None` is the clock.
    title: Option<String>,
    answers: bool,
    is_over: bool,
    /// Counts the changes, so that none is missed.
    changes: u64,
}

#[derive(Default)]
struct Desk {
    wanted: Shared<Wanted>,
    changed: Condvar,
}

impl Desk {
    /// Nobody holds this for longer than it takes to copy a title.
    fn look(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Wanted)) {
        let mut wanted = self.look();
        change(&mut wanted);
        wanted.changes += 1;
        self.changed.notify_all();
    }

    /// Waits until something changed since `seen`, or for this long.
    fn wait(&self, seen: u64, longest: Duration) {
        let same = |wanted: &mut Wanted| wanted.changes == seen;
        let waited = self
            .changed
            .wait_timeout_while(self.look(), longest, same)
            .unwrap_or_else(PoisonError::into_inner);
        drop(waited);
    }
}

/// Decides between a title and the clock.
#[derive(Default)]
struct Screen {
    /// The launch that somebody came back from, although nobody said that it is over.
    left: Option<Id>,
    /// The launch on the display, and since when.
    shown: Option<(Id, Instant)>,
}

impl Screen {
    /// The title for the newest launch.
    fn show(&mut self, last: Option<(Id, LaunchState, String)>, now: Instant) -> Next {
        use LaunchState::{Dispatching, Ended, Failed, HandedOff, Reserved, Running, Unknown};
        let Some((id, state, title)) = last else {
            return Next::Clock;
        };
        let plays = match state {
            // It is not certain yet that anything starts.
            Reserved | Dispatching => return Next::Same,
            Running => true,
            // One that ended too soon to be a game may have opened the real one.
            HandedOff | Unknown => self.left.as_ref() != Some(&id),
            Ended | Failed => false,
        };
        if !plays {
            self.shown = None;
            return Next::Clock;
        }
        if self.shown.as_ref().is_none_or(|(shown, _)| *shown != id) {
            self.shown = Some((id, now));
        }
        Next::Title(title)
    }

    fn in_use(&mut self, now: Instant) {
        // Whatever started since the TV app came to the front was not left.
        if let Some((id, since)) = &self.shown
            && now - *since >= IN_FRONT
        {
            self.left = Some(id.clone());
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Same,
    Clock,
    Title(String),
}

pub struct Display {
    data: PathBuf,
    desk: Arc<Desk>,
    screen: Shared<Screen>,
    look_again: Notify,
    log: Arc<Log>,
}

impl Display {
    /// Looks for nothing until it is turned on.
    pub fn open(data: &Path, ports: DisplayPorts, log: Arc<Log>) -> Self {
        Self::with(data, ports, log, PACE)
    }

    fn with(data: &Path, ports: DisplayPorts, log: Arc<Log>, pace: Pace) -> Self {
        let desk = Arc::new(Desk::default());
        let thread = std::thread::Builder::new().name("display".into());
        let result = thread.spawn({
            let (desk, log) = (desk.clone(), log.clone());
            move || serve(&desk, &ports, pace, &log)
        });
        // Everything else works without it.
        if let Err(error) = result {
            log.problem("the front-panel display", &error);
        }
        Self {
            data: data.into(),
            desk,
            screen: Shared::default(),
            look_again: Notify::new(),
            log,
        }
    }

    /// Reads `display.json` again, too.
    pub fn turn(&self, on: bool) {
        let boards = on.then(|| {
            boards(&self.data).unwrap_or_else(|error| {
                self.log.problem("display.json", &error);
                MICRO.to_vec()
            })
        });
        self.desk.change(|wanted| wanted.boards = boards);
        self.look_again.notify_one();
    }

    /// Whether a display answers. `None` while the owner wants none.
    pub fn answers(&self) -> Option<bool> {
        let wanted = self.desk.look();
        wanted.boards.as_ref().map(|_| wanted.answers)
    }

    /// Somebody has been in the TV app for a while, so they left a game that was handed off.
    pub fn in_use(&self) {
        self.screen().in_use(Instant::now());
        self.look_again.notify_one();
    }

    /// The last launch is over, unless it certainly runs.
    pub async fn leave_behind(&self, library: &Mutex<Library>) {
        match library.lock().await.last_launch().await {
            Ok(last) => self.screen().left = last.map(|(id, ..)| id),
            Err(error) => self.log.problem("the front-panel display", &error),
        }
    }

    fn screen(&self) -> MutexGuard<'_, Screen> {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Follows what is written down about launches. Never returns, because the service would end.
    pub async fn follow(&self, library: &Mutex<Library>) {
        let mut changed = library.lock().await.watch();
        loop {
            if self.answers().is_some() {
                let last = library.lock().await.last_launch().await;
                match last {
                    Ok(last) => self.show(last),
                    Err(error) => self.log.problem("the front-panel display", &error),
                }
            }
            tokio::select! {
                result = changed.changed() => if result.is_err() {
                    std::future::pending::<()>().await;
                },
                () = self.look_again.notified() => {}
            }
        }
    }

    fn show(&self, last: Option<(Id, LaunchState, String)>) {
        let title = match self.screen().show(last, Instant::now()) {
            Next::Same => return,
            Next::Clock => None,
            Next::Title(title) => Some(title),
        };
        if self.desk.look().title != title {
            self.desk.change(|wanted| wanted.title = title);
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        self.desk.change(|wanted| wanted.is_over = true);
    }
}

/// The thread that has the port.
fn serve(desk: &Desk, ports: &DisplayPorts, pace: Pace, log: &Log) {
    let mut port: Option<Box<dyn Port>> = None;
    let mut strangers = Vec::new();
    loop {
        let wanted = desk.look();
        if wanted.is_over {
            return;
        }
        let seen = wanted.changes;
        let (boards, title) = (wanted.boards.clone(), wanted.title.clone());
        drop(wanted);
        let had_one = port.is_some();
        let Some(boards) = boards else {
            port = None;
            strangers.clear();
            desk.look().answers = false;
            desk.wait(seen, Duration::MAX);
            continue;
        };
        if port.is_none() {
            port = find(desk, ports, &boards, pace, &mut strangers);
        }
        let text = message(title.as_deref());
        // A port that was unplugged fails, and is looked for again.
        port = port.and_then(|mut port| port.write_all(text.as_bytes()).ok().map(|()| port));
        desk.look().answers = port.is_some();
        if port.is_some() != had_one {
            log.display(port.is_some());
        }
        if port.is_some() {
            desk.wait(seen, pace.repeat);
        } else {
            // A new title is no reason to look sooner.
            let next = Instant::now() + pace.try_again;
            let mut seen = seen;
            while let Some(left) = next.checked_duration_since(Instant::now())
                && !left.is_zero()
            {
                desk.wait(seen, left);
                let wanted = desk.look();
                if wanted.is_over || wanted.boards.as_ref() != Some(&boards) {
                    break;
                }
                seen = wanted.changes;
            }
        }
    }
}

/// The first display that answers. One that is missing or busy is nothing to tell anybody about.
fn find(
    desk: &Desk,
    ports: &DisplayPorts,
    boards: &[UsbId],
    pace: Pace,
    strangers: &mut Vec<(String, Instant)>,
) -> Option<Box<dyn Port>> {
    let there = (ports.list)().unwrap_or_default();
    // One that was unplugged can come back as another device.
    strangers.retain(|(name, until)| {
        Instant::now() < *until && there.iter().any(|(_, port)| port == name)
    });
    for (id, name) in there {
        if !boards.contains(&id) || strangers.iter().any(|(stranger, _)| *stranger == name) {
            continue;
        }
        // Another program can have it.
        let Ok(mut port) = (ports.open)(&name, pace.step) else {
            continue;
        };
        match is_display(desk, port.as_mut(), pace) {
            Ok(true) => return Some(port),
            Ok(false) => strangers.push((name, Instant::now() + pace.leave_alone)),
            Err(_) => {}
        }
    }
    None
}

fn is_display(desk: &Desk, port: &mut dyn Port, pace: Pace) -> io::Result<bool> {
    let end = Instant::now() + pace.hello;
    let mut heard = Vec::new();
    while Instant::now() < end {
        port.write_all(QUESTION.as_bytes())?;
        let next = Instant::now() + pace.ask;
        while Instant::now() < next {
            let wanted = desk.look();
            if wanted.is_over || wanted.boards.is_none() {
                return Err(ErrorKind::Interrupted.into());
            }
            drop(wanted);
            let mut some = [0; 64];
            let count = match port.read(&mut some) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::TimedOut => continue,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            heard.extend_from_slice(&some[..count]);
            while let Some(end) = heard.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = heard.drain(..=end).collect();
                if line.trim_ascii() == ANSWER.as_bytes() {
                    return Ok(true);
                }
            }
            if heard.len() > LONGEST_ANSWER {
                heard.clear();
            }
        }
    }
    Ok(false)
}

fn message(title: Option<&str>) -> String {
    match title {
        Some(title) => format!("T:{}\n", plain(title)),
        None => format!("C:{}\n", jiff::ZonedDateTime::now().strftime("%H:%M")),
    }
}

/// The title in the few letters that a small display has.
fn plain(title: &str) -> String {
    let title = title.replace(['™', '®', '©'], "");
    let plain = deunicode::deunicode_with_tofu(&title, "");
    let printable = plain.split(|one: char| !one.is_ascii_graphic());
    let words: Vec<&str> = printable.filter(|word| !word.is_empty()).collect();
    let mut plain = words.join(" ");
    plain.truncate(LONGEST_TITLE);
    plain.truncate(plain.trim_end().len());
    if plain.is_empty() {
        return "Now playing".into();
    }
    plain
}

#[cfg(test)]
mod tests;
