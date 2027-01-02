//! What only the operating system can do: start programs, notice the remote's Home button and put a
//! window in front. Works on Windows. Elsewhere the button and the window are left to the owner.

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod discs;
mod drives;
#[cfg_attr(not(target_os = "linux"), path = "no_screen.rs")]
mod screen;

pub use discs::{Disc, DiscDrive, DiscWatch};
pub use drives::{Volume, eject, free_space, volumes};
pub use screen::{behind, close_behind, show_again, show_behind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    /// Where it looks for its own files.
    pub folder: PathBuf,
    pub arguments: Arguments,
    /// What it finds in its environment besides what this program has.
    pub environment: Vec<(&'static str, OsString)>,
    /// A file for what it says. Nobody hears it otherwise.
    pub says: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arguments {
    /// One line, passed on as it is, because every Windows program splits it in its own way.
    Line(String),
    List(Vec<OsString>),
}

/// Starts it without a shell, so nothing in the arguments can run another program.
pub fn start(program: &Program) -> io::Result<Child> {
    let mut command = Command::new(&program.path);
    command.current_dir(&program.folder);
    command.envs(
        program
            .environment
            .iter()
            .map(|(name, value)| (name, value)),
    );
    match &program.arguments {
        Arguments::List(list) => {
            command.args(list);
        }
        #[cfg(windows)]
        Arguments::Line(line) => {
            std::os::windows::process::CommandExt::raw_arg(&mut command, line);
        }
        #[cfg(not(windows))]
        Arguments::Line(line) => {
            command.args(split(line));
        }
    }
    quiet(&mut command);
    if let Some(says) = &program.says {
        let file = std::fs::File::create(says)?;
        command.stdout(file.try_clone()?).stderr(file);
    }
    command.spawn()
}

/// Splits a line as most Windows programs do: quotes keep spaces together, and a backslash only means
/// something in front of a quote.
#[cfg(not(windows))]
pub fn split(line: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    let mut backslashes = 0;
    for letter in line.chars() {
        if letter == '\\' {
            backslashes += 1;
            continue;
        }
        let meant = if letter == '"' {
            backslashes / 2
        } else {
            backslashes
        };
        let escaped = letter == '"' && backslashes % 2 == 1;
        if backslashes > 0 {
            let text = current.get_or_insert_default();
            text.extend(std::iter::repeat_n('\\', meant));
            backslashes = 0;
        }
        match letter {
            '"' if !escaped => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            ' ' | '\t' if !quoted => all.extend(current.take()),
            letter => current.get_or_insert_default().push(letter),
        }
    }
    if backslashes > 0 {
        let text = current.get_or_insert_default();
        text.extend(std::iter::repeat_n('\\', backslashes));
    }
    all.extend(current);
    all
}

/// Whether Windows refused to start a program because it wants to run as administrator.
pub fn needs_administrator(error: &io::Error) -> bool {
    const ELEVATION_REQUIRED: i32 = 740;
    cfg!(windows) && error.raw_os_error() == Some(ELEVATION_REQUIRED)
}

/// Asks the Steam client to start a game. The client starts too if it has to.
pub fn start_with_steam(app: u32) -> io::Result<()> {
    tell_steam(&steam_address(app))
}

/// Opens Steam for a person with a controller, who installs games there.
pub fn open_steam() -> io::Result<()> {
    tell_steam("steam://open/bigpicture")
}

/// Gives Steam one of its own addresses, such as `steam://install/620`.
pub fn tell_steam(address: &str) -> io::Result<()> {
    // Without a desktop, nothing may know which program takes such an address. Bazzite starts Steam with more
    // than its own program does.
    let folders = std::env::var_os("PATH").filter(|_| cfg!(target_os = "linux"));
    let found = ["bazzite-steam", "steam"].into_iter().find_map(|name| {
        let mut folders = std::env::split_paths(folders.as_ref()?);
        folders.find_map(|folder| Some(folder.join(name)).filter(|program| program.is_file()))
    });
    match found {
        Some(steam) => spawn(Command::new(steam).arg(address)),
        None => open(address.as_ref()),
    }
}

/// Opens a file in the program that the owner uses for its kind.
pub fn open_file(file: &Path) -> io::Result<()> {
    if !file.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    open(file.as_os_str())
}

fn open(target: &OsStr) -> io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    spawn(command.arg(target))
}

fn spawn(command: &mut Command) -> io::Result<()> {
    let mut child = quiet(command).spawn()?;
    // Without this, Linux would keep a trace of it once it is done.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn steam_address(app: u32) -> String {
    format!("steam://rungameid/{app}")
}

/// Like `Command::output`, for a program that may hang. PowerShell does when the virus scanner is stuck.
pub fn output_within(command: &mut Command, limit: Duration) -> io::Result<Output> {
    output_of(command, &[], limit)
}

/// The same for a program that reads `input`. Unlike an argument, nobody else can see that.
pub fn output_of(command: &mut Command, input: &[u8], limit: Duration) -> io::Result<Output> {
    let end = Instant::now() + limit;
    let stdin = if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    };
    let mut child = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        // One that reads nothing says why in its output.
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let stdout = all_of(child.stdout.take());
    let stderr = all_of(child.stderr.take());
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= end {
            let name = command.get_program().to_string_lossy();
            let error = format!("{name} did not answer within {} seconds", limit.as_secs());
            let _ = child.kill();
            // Even a program that was ended can take long to go.
            std::thread::spawn(move || child.wait());
            return Err(io::Error::new(io::ErrorKind::TimedOut, error));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A program that it started can keep these open.
    let rest = |pipe: mpsc::Receiver<Vec<u8>>| pipe.recv_timeout(Duration::from_secs(1));
    Ok(Output {
        status,
        stdout: rest(stdout).unwrap_or_default(),
        stderr: rest(stderr).unwrap_or_default(),
    })
}

fn all_of(pipe: Option<impl io::Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut text);
        }
        let _ = sender.send(text);
    });
    receiver
}

fn quiet(command: &mut Command) -> &mut Command {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
}

/// Calls `pressed` for each press of the green button on a Media Center remote. Windows sees that
/// as Win+Alt+Enter. Fails when another program has those keys.
#[cfg(windows)]
pub fn on_home_button(pressed: impl Fn() + Send + 'static) -> io::Result<()> {
    use winapi_easy::input::VirtualKey;
    use winapi_easy::input::hotkey::{GlobalHotkeySet, Modifier};

    let (answer, registered) = mpsc::channel();
    // Windows tells only the thread that asked.
    std::thread::spawn(move || {
        let mut keys = GlobalHotkeySet::new();
        let result = keys.add_hotkey(0, Modifier::Win + Modifier::Alt + VirtualKey::Return);
        let failed = result.is_err();
        if answer.send(result).is_err() || failed {
            return;
        }
        let result = keys.listen_for_hotkeys(|_| {
            pressed();
            io::Result::Ok(())
        });
        if let Err(error) = result {
            eprintln!("The Home button stopped working: {error}");
        }
    });
    registered.recv().map_err(io::Error::other)?
}

/// Calls `pressed` when somebody holds the button in the middle of a controller. A short press belongs to the
/// game, or to Steam.
#[cfg(target_os = "linux")]
pub fn on_home_button(pressed: impl Fn() + Send + 'static) -> io::Result<()> {
    use gilrs::{Button, EventType, Gilrs};

    const LOOK: Duration = Duration::from_millis(100);
    const LONG: Duration = Duration::from_millis(700);
    let (answer, ready) = mpsc::channel();
    // What reads the controllers stays in the thread that made it.
    std::thread::spawn(move || {
        let mut pads = match Gilrs::new() {
            Ok(pads) => pads,
            Err(error) => return drop(answer.send(Err(error.to_string()))),
        };
        let _ = answer.send(Ok(()));
        let mut since: Option<Instant> = None;
        loop {
            let mut event = pads.next_event_blocking(Some(LOOK));
            while let Some(gilrs::Event { event: what, .. }) = event {
                match what {
                    EventType::ButtonPressed(Button::Mode, _) => since = Some(Instant::now()),
                    EventType::ButtonReleased(Button::Mode, _) | EventType::Disconnected => {
                        since = None;
                    }
                    _ => {}
                }
                event = pads.next_event();
            }
            if since.is_some_and(|since| since.elapsed() >= LONG) {
                since = None;
                pressed();
            }
        }
    });
    let ready = ready.recv().map_err(io::Error::other)?;
    ready.map_err(io::Error::other)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn on_home_button(_: impl Fn() + Send + 'static) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Puts a window of the TV app in front, and says whether there was one. Windows only allows this
/// for a while after this program got a key press, or was started by the program in front.
#[cfg(windows)]
pub fn bring_to_front(title: &str) -> io::Result<bool> {
    use winapi_easy::ui::window::{WindowHandle, WindowShowState};

    const GODOT: &str = "Engine";
    let ours = WindowHandle::get_toplevel_windows()?
        .into_iter()
        .find(|window| {
            window.is_visible()
                && window.get_caption_text() == title
                && window.get_class_name().is_ok_and(|class| class == GODOT)
        });
    let Some(window) = ours else {
        return Ok(false);
    };
    if window.get_placement()?.get_show_state() == Some(WindowShowState::ShowMinimized) {
        window.set_show_state(WindowShowState::Restore)?;
    }
    window.set_as_foreground()?;
    Ok(true)
}

/// The TV app does this itself where the system lets it. On our own system nobody else would.
#[cfg(not(windows))]
pub fn bring_to_front(_title: &str) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("XDG_CURRENT_DESKTOP").is_some_and(|name| name == "media-center") {
        return show_again(_title);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_gets_an_address() {
        assert_eq!(steam_address(12), "steam://rungameid/12");
    }

    #[test]
    fn a_program_starts_in_its_folder_with_its_arguments() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        let program = Program {
            path: std::env::current_exe().unwrap(),
            folder,
            arguments: Arguments::Line("--exact tests::is_started --ignored".into()),
            environment: Vec::new(),
            says: None,
        };
        assert!(start(&program).unwrap().wait().unwrap().success());
        let list = ["--exact", "tests::is_started", "--ignored"];
        let program = Program {
            arguments: Arguments::List(list.map(OsString::from).into()),
            ..program
        };
        assert!(start(&program).unwrap().wait().unwrap().success());
        let gone = Program {
            path: "no such program".into(),
            ..program
        };
        assert!(start(&gone).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn a_line_is_split_as_on_windows() {
        for (line, expected) in [
            ("", &[] as &[&str]),
            ("  -a   b ", &["-a", "b"]),
            (
                r#"-conf "..\a b.conf" -c exit"#,
                &["-conf", r"..\a b.conf", "-c", "exit"],
            ),
            (r#"-x="1 2"3 """#, &["-x=1 23", ""]),
            (r#"a\"b c:\d\"#, &["a\"b", r"c:\d\"]),
            (r#""c:\d e\\" f"#, &[r"c:\d e\", "f"]),
        ] {
            assert_eq!(split(line), expected, "{line}");
        }
    }

    #[test]
    fn a_program_that_hangs_is_given_up() {
        let this = || {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.args(["--ignored", "--exact"]);
            command
        };
        let answer = output_within(
            this().args(["--nocapture", "tests::speaks"]),
            Duration::from_secs(20),
        );
        let answer = answer.unwrap();
        assert!(answer.status.success());
        assert!(String::from_utf8_lossy(&answer.stdout).contains("Harbor"));

        let began = Instant::now();
        let hangs = output_within(this().arg("tests::hangs"), Duration::from_millis(300));
        assert_eq!(hangs.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(began.elapsed() < Duration::from_secs(20));
    }

    #[test]
    #[ignore = "the test above starts it"]
    fn speaks() {
        println!("Harbor");
    }

    #[test]
    #[ignore = "a test above starts it"]
    fn hangs() {
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    #[ignore = "a test above starts it"]
    fn is_started() {
        let folder = std::env::temp_dir().canonicalize().unwrap();
        assert_eq!(
            std::env::current_dir().unwrap().canonicalize().unwrap(),
            folder
        );
    }

    /// Only one program can have the keys, so the second one is told.
    #[cfg(windows)]
    #[test]
    fn the_green_button_belongs_to_one_program() {
        let first = on_home_button(|| {});
        let second = on_home_button(|| {});
        assert!(second.is_err(), "{first:?}");
    }
}
