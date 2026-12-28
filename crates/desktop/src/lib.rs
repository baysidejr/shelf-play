//! What only the operating system can do: start programs, notice the remote's Home button and put a
//! window in front. Works on Windows. Elsewhere the button and the window are left to the owner.

use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

/// A program with its arguments, as its maker wrote them for Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    /// Where it looks for its own files.
    pub folder: PathBuf,
    pub arguments: String,
}

/// Starts it without a shell, so nothing in the arguments can run another program.
pub fn start(program: &Program) -> io::Result<Child> {
    let mut command = Command::new(&program.path);
    command.current_dir(&program.folder);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut command, &program.arguments);
    #[cfg(not(windows))]
    command.args(program.arguments.split_whitespace());
    quiet(&mut command).spawn()
}

/// Whether Windows refused to start a program because it wants to run as administrator.
pub fn needs_administrator(error: &io::Error) -> bool {
    const ELEVATION_REQUIRED: i32 = 740;
    cfg!(windows) && error.raw_os_error() == Some(ELEVATION_REQUIRED)
}

/// Asks the Steam client to start a game. The client starts too if it has to.
pub fn start_with_steam(app: u32) -> io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    let mut child = quiet(command.arg(steam_address(app))).spawn()?;
    // It is done in a moment. Without this, Linux would keep a trace of it.
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn steam_address(app: u32) -> String {
    format!("steam://rungameid/{app}")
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
    use std::sync::mpsc;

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

#[cfg(not(windows))]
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

/// The TV app does this itself where the system lets it.
#[cfg(not(windows))]
pub fn bring_to_front(_: &str) -> io::Result<bool> {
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
            arguments: "--exact tests::is_started --ignored".into(),
        };
        assert!(start(&program).unwrap().wait().unwrap().success());
        let gone = Program {
            path: "no such program".into(),
            ..program
        };
        assert!(start(&gone).is_err());
    }

    #[test]
    #[ignore = "the test above starts it"]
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
