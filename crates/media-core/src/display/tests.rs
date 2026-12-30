use std::sync::atomic::{AtomicUsize, Ordering};

use broker::{Broker, End, Launcher, Started};
use contracts::LaunchRequest;
use library::{Installed, Origin};
use tokio::sync::oneshot;

use super::*;

/// The same steps as in `PACE`, for tests that don't wait long.
const QUICK: Pace = Pace {
    step: Duration::from_millis(5),
    ask: Duration::from_millis(30),
    hello: Duration::from_millis(400),
    repeat: Duration::from_millis(50),
    try_again: Duration::from_millis(30),
    leave_alone: Duration::from_millis(300),
};
const LONGEST: Duration = Duration::from_secs(10);
const COM7: &str = "COM7";

/// Stands in for the Arduino and its USB port.
struct Board {
    id: UsbId,
    /// `None` while it is unplugged.
    name: Option<&'static str>,
    /// Another program has the port.
    is_busy: bool,
    /// Writing to it never ends.
    hangs: bool,
    answer: &'static str,
    /// The first questions after its port opens, which it misses while it starts.
    misses: usize,
    asked: usize,
    opened: usize,
    is_open: bool,
    listed: usize,
    heard: Vec<String>,
}

type Table = Arc<Shared<Board>>;

fn board() -> Table {
    Arc::new(Shared::new(Board {
        id: MICRO[0],
        name: Some(COM7),
        is_busy: false,
        hangs: false,
        answer: "HPDEC 1\r\n",
        misses: 0,
        asked: 0,
        opened: 0,
        is_open: false,
        listed: 0,
        heard: Vec::new(),
    }))
}

struct Wire {
    board: Table,
    name: String,
    line: Vec<u8>,
    /// What was in its memory, and then its answers.
    says: Vec<u8>,
}

impl Wire {
    fn board(&self) -> io::Result<MutexGuard<'_, Board>> {
        let board = self.board.lock().unwrap();
        if board.name != Some(&self.name) {
            return Err(ErrorKind::BrokenPipe.into());
        }
        Ok(board)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        while self.board()?.hangs {
            std::thread::sleep(Duration::from_millis(1));
        }
        for byte in bytes {
            self.line.push(*byte);
            if *byte != b'\n' {
                continue;
            }
            let line = String::from_utf8(std::mem::take(&mut self.line)).unwrap();
            assert!(line.is_ascii(), "{line}");
            let mut board = self.board()?;
            if line == QUESTION {
                board.asked += 1;
                let answer = board.answer;
                let is_awake = board.asked > board.misses;
                drop(board);
                if is_awake {
                    self.says.extend(answer.as_bytes());
                }
            } else {
                board.heard.push(line.trim_end().into());
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Wire {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        drop(self.board()?);
        // An answer arrives in pieces.
        let count = self.says.len().min(3);
        if count == 0 {
            std::thread::sleep(Duration::from_millis(1));
            return Err(ErrorKind::TimedOut.into());
        }
        for (to, from) in bytes.iter_mut().zip(self.says.drain(..count)) {
            *to = from;
        }
        Ok(count)
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        self.board.lock().unwrap().is_open = false;
    }
}

fn ports(board: &Table) -> DisplayPorts {
    let (listed, opened) = (board.clone(), board.clone());
    DisplayPorts {
        list: Arc::new(move || {
            let mut board = listed.lock().unwrap();
            board.listed += 1;
            let name = board.name.map(|name| (board.id, name.to_owned()));
            Ok(name.into_iter().collect())
        }),
        open: Arc::new(move |name, _| {
            let mut board = opened.lock().unwrap();
            if board.is_busy {
                return Err(ErrorKind::PermissionDenied.into());
            }
            assert!(!board.is_open, "a port opens once");
            (board.is_open, board.asked) = (true, 0);
            board.opened += 1;
            Ok(Box::new(Wire {
                board: opened.clone(),
                name: name.into(),
                line: Vec::new(),
                says: b"DEC 1\n".into(),
            }))
        }),
    }
}

fn until(what: &str, board: &Table, ready: impl Fn(&Board) -> bool) {
    let end = Instant::now() + LONGEST;
    while !ready(&board.lock().unwrap()) {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Waits for messages that are sent from now on.
fn shows(board: &Table, text: &str) {
    board.lock().unwrap().heard.clear();
    until(text, board, |board| {
        let last = board.heard.last();
        last.is_some_and(|last| last.starts_with(text))
    });
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("shelf-play-display-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn display(&self, board: &Table) -> Display {
        let log = Arc::new(Log::open(&self.0));
        Display::with(&self.0, ports(board), log, QUICK)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Windows may still have the closed library open.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_title_becomes_one_short_plain_line() {
    for (title, expected) in [
        ("Pokémon: L'Été", "Pokemon: L'Ete"),
        (
            "Assassin’s Creed® – Brotherhood™",
            "Assassin's Creed - Brotherhood",
        ),
        ("Two\r\nlines\tC:12:00", "Two lines C:12:00"),
        ("Straße 7 Ærø", "Strasse 7 AEro"),
        ("\u{e000}", "Now playing"),
        ("", "Now playing"),
    ] {
        assert_eq!(plain(title), expected);
    }
    let long = plain(&"word ".repeat(30));
    assert!(
        long.len() <= LONGEST_TITLE && !long.ends_with(' '),
        "{long}"
    );
    assert_eq!(message(Some("Dawn\n")), "T:Dawn\n");
    let clock = message(None);
    let clock: Vec<char> = clock.chars().collect();
    assert_eq!((clock.len(), clock[4], clock[7]), (8, ':', '\n'));
}

/// The real way to open a port, on two ends that the system joins.
#[cfg(target_os = "linux")]
#[test]
fn a_real_port_carries_the_messages() {
    use serialport::{SerialPort, TTYPort};

    let (mut far, near) = TTYPort::pair().unwrap();
    let name = near.name().unwrap();
    drop(near);
    far.set_timeout(LONGEST).unwrap();
    let board = std::thread::spawn(move || {
        let mut line = Vec::new();
        let mut lines = Vec::new();
        while lines.len() < 2 {
            let mut one = [0];
            far.read_exact(&mut one).unwrap();
            line.extend(one);
            if one != *b"\n" {
                continue;
            }
            if line == QUESTION.as_bytes() {
                far.write_all(b"HPDEC 1\r\n").unwrap();
            }
            lines.push(String::from_utf8(std::mem::take(&mut line)).unwrap());
        }
        lines
    });
    let mut port = (DisplayPorts::default().open)(&name, PACE.step).unwrap();
    let desk = Desk::default();
    desk.change(|wanted| wanted.boards = Some(MICRO.into()));
    assert!(is_display(&desk, port.as_mut(), PACE).unwrap());
    port.write_all(message(Some("Dawn")).as_bytes()).unwrap();
    assert_eq!(board.join().unwrap(), [QUESTION, "T:Dawn\n"]);
}

#[test]
fn only_a_board_that_gives_the_right_answer_is_used() {
    let (folder, board) = (Folder::new("answer"), board());
    let display = folder.display(&board);
    std::thread::sleep(QUICK.try_again * 3);
    assert_eq!(display.answers(), None);
    assert_eq!(board.lock().unwrap().listed, 0, "it is off");

    // Not one of ours, so it isn't even opened.
    board.lock().unwrap().id = UsbId(0x2341, 0x0043);
    display.turn(true);
    until("it looks again", &board, |board| board.listed > 3);
    assert_eq!(board.lock().unwrap().opened, 0);
    assert_eq!(display.answers(), Some(false));

    // Somebody else's own board, which starts again whenever its port opens.
    std::fs::write(folder.0.join("display.json"), r#"{"usb": ["2341:0043"]}"#).unwrap();
    board.lock().unwrap().misses = 3;
    display.turn(true);
    shows(&board, "C:");
    assert_eq!(display.answers(), Some(true));
    until("it says so again", &board, |board| board.heard.len() > 3);

    display.turn(false);
    until("the port is free", &board, |board| !board.is_open);

    // The same board with another program in it, and one that says nothing.
    for answer in ["HPDEC 2\n", "HPDEC 12\n", ""] {
        {
            let mut board = board.lock().unwrap();
            (board.answer, board.opened) = (answer, 0);
            board.heard.clear();
        }
        display.turn(true);
        until("it is asked", &board, |board| {
            board.opened == 1 && !board.is_open
        });
        std::thread::sleep(QUICK.try_again * 3);
        let now = board.lock().unwrap();
        assert_eq!((now.opened, now.heard.len()), (1, 0), "it is left alone");
        drop(now);
        until("it gets another chance", &board, |board| board.opened == 2);
        display.turn(false);
        until("the port is free", &board, |board| !board.is_open);
    }

    // The Micro still works when the owner's list is damaged.
    std::fs::write(folder.0.join("display.json"), r#"{"usb": ["COM7"]}"#).unwrap();
    let id = MICRO[1];
    {
        let mut board = board.lock().unwrap();
        (board.id, board.answer) = (id, "HPDEC 1\n");
    }
    display.turn(true);
    shows(&board, "C:");
    drop(display);
    until("the port is free", &board, |board| !board.is_open);
}

#[test]
fn a_busy_or_unplugged_board_is_found_again() {
    let (folder, board) = (Folder::new("plug"), board());
    board.lock().unwrap().is_busy = true;
    let display = folder.display(&board);
    display.turn(true);
    until("it looks again", &board, |board| board.listed > 3);
    board.lock().unwrap().is_busy = false;
    shows(&board, "C:");

    board.lock().unwrap().name = None;
    until("the port is free", &board, |board| !board.is_open);
    let listed = board.lock().unwrap().listed;
    until("it looks again", &board, |board| board.listed > listed + 3);
    assert_eq!(display.answers(), Some(false));
    display
        .desk
        .change(|wanted| wanted.title = Some("Dawn".into()));
    board.lock().unwrap().name = Some("COM12");
    shows(&board, "T:Dawn");
    assert_eq!(display.answers(), Some(true));
}

#[test]
fn a_launch_that_was_handed_off_ends_when_the_tv_app_is_used() {
    use LaunchState::{Dispatching, Ended, HandedOff, Running, Unknown};
    let id = |name: &str| serde_json::from_value::<Id>(name.into()).unwrap();
    let mut screen = Screen::default();
    let start = Instant::now();
    let title = || Next::Title("Dawn".into());
    let show = |screen: &mut Screen, name, state, now| {
        screen.show(Some((id(name), state, "Dawn".into())), now)
    };
    assert_eq!(screen.show(None, start), Next::Clock);
    assert_eq!(show(&mut screen, "one", Dispatching, start), Next::Same);
    assert_eq!(show(&mut screen, "one", HandedOff, start), title());
    // The TV app was in front since before the launch.
    screen.in_use(start + IN_FRONT / 2);
    assert_eq!(show(&mut screen, "one", HandedOff, start), title());
    screen.in_use(start + IN_FRONT);
    assert_eq!(show(&mut screen, "one", HandedOff, start), Next::Clock);
    // Nothing brings it back but another launch, or the news that it runs.
    assert_eq!(show(&mut screen, "one", Unknown, start), Next::Clock);
    assert_eq!(show(&mut screen, "two", Unknown, start), title());
    assert_eq!(show(&mut screen, "two", Ended, start), Next::Clock);
    assert_eq!(show(&mut screen, "three", Running, start), title());
    screen.in_use(start + IN_FRONT);
    assert_eq!(show(&mut screen, "three", Running, start), title());
}

/// Starts what the test says.
#[derive(Clone, Default)]
struct Scripted(Arc<Shared<Vec<Started>>>);

impl Launcher for Scripted {
    async fn start(&self, _: &Installed) -> Started {
        self.0.lock().unwrap().remove(0)
    }
}

struct Room {
    library: Arc<Mutex<Library>>,
    broker: Broker<Scripted>,
    script: Scripted,
    profile: Id,
    display: Arc<Display>,
    launches: AtomicUsize,
    // Goes last, after everything that uses it.
    folder: Folder,
}

impl Room {
    /// With two films, Dawn and Harbor.
    async fn new(name: &str, board: &Table) -> Self {
        let folder = Folder::new(name);
        let mut library = Library::open(&folder.0).await.unwrap();
        let profile = library.first_profile().await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO works (id, kind, title, sort_title) VALUES
                 ('dawn', 'movie', 'Dawn', 'dawn'), ('harbor', 'movie', 'Hárbor', 'harbor');
             INSERT INTO editions VALUES ('e1', 'dawn', ''), ('e2', 'harbor', '');
             INSERT INTO sources (id, edition_id, work_id, provider, external_id) VALUES
                 ('s1', 'e1', 'dawn', 'file', '1'), ('s2', 'e2', 'harbor', 'file', '2');
             INSERT INTO installations (id, source_id, root_ref, relative_path, available)
                 VALUES ('i1', 's1', 'films', '1', 1), ('i2', 's2', 'films', '2', 1);",
        )
        .execute(library.database())
        .await
        .unwrap();
        let library = Arc::new(Mutex::new(library));
        let script = Scripted::default();
        let broker = Broker::new(library.clone(), script.clone()).await.unwrap();
        let display = Arc::new(folder.display(board));
        display.leave_behind(&library).await;
        tokio::spawn({
            let (display, library) = (display.clone(), library.clone());
            async move { display.follow(&library).await }
        });
        Self {
            library,
            broker,
            script,
            profile,
            display,
            launches: AtomicUsize::new(0),
            folder,
        }
    }

    async fn launch(&self, work: &str, started: Started) -> LaunchState {
        self.script.0.lock().unwrap().push(started);
        let key = self.launches.fetch_add(1, Ordering::SeqCst).to_string();
        let request: LaunchRequest =
            serde_json::from_value(serde_json::json!({ "workId": work })).unwrap();
        let broker = &self.broker;
        let answer = broker.launch(&self.profile, &key, Origin::Remote, &request);
        answer.await.unwrap().unwrap().state
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_display_follows_what_plays() {
    let board = board();
    let room = Room::new("follow", &board).await;
    room.display.turn(true);
    shows(&board, "C:");

    let (end, told) = oneshot::channel();
    room.launch("dawn", Started::Running(told)).await;
    shows(&board, "T:Dawn");
    end.send(End::Over).unwrap();
    shows(&board, "C:");

    let failed = room.launch("dawn", Started::No("COPY_MISSING")).await;
    assert_eq!(failed, LaunchState::Failed);
    shows(&board, "C:");
    assert!(
        !board
            .lock()
            .unwrap()
            .heard
            .iter()
            .any(|text| text.starts_with("T:"))
    );

    // It ended so soon that it may have opened the real game.
    let (end, told) = oneshot::channel();
    room.launch("harbor", Started::Running(told)).await;
    end.send(End::Unclear).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    shows(&board, "T:Harbor");
    room.launch("dawn", Started::HandedOff).await;
    shows(&board, "T:Dawn");
    room.display.in_use();
    tokio::time::sleep(IN_FRONT).await;
    shows(&board, "T:Dawn");
    room.display.in_use();
    shows(&board, "C:");

    // Somebody who turns it on is in Settings, and not in the last game.
    room.display.turn(false);
    room.launch("harbor", Started::HandedOff).await;
    room.display.leave_behind(&room.library).await;
    room.display.turn(true);
    shows(&board, "C:");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_display_that_hangs_holds_nothing_up() {
    let board = board();
    let room = Room::new("hang", &board).await;
    room.display.turn(true);
    shows(&board, "C:");
    board.lock().unwrap().hangs = true;
    std::thread::sleep(QUICK.repeat * 2);

    let begin = Instant::now();
    for work in ["dawn", "harbor", "dawn"] {
        let state = room.launch(work, Started::HandedOff).await;
        assert_eq!(state, LaunchState::HandedOff);
        room.display.in_use();
        assert!(room.display.answers().is_some());
    }
    room.display.turn(false);
    room.display.turn(true);
    assert!(begin.elapsed() < Duration::from_secs(2));

    // It goes on with the newest title, and skips the ones in between.
    room.launch("harbor", Started::HandedOff).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    board.lock().unwrap().heard.clear();
    board.lock().unwrap().hangs = false;
    shows(&board, "T:Harbor");
    assert!(room.folder.0.is_dir());
}
