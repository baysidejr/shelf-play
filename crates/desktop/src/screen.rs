//! The windows on a screen that shows one at a time, as the Media Center system does. Gamescope and Cage put
//! the window that opened last in front, so a window gets there by leaving for a moment.

use std::io;
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, MapState, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// Smaller ones are not what somebody looks at. Steam has many of those.
const SMALLEST: (u16, u16) = (320, 240);
/// How long a program may take to close by itself.
const CLOSING: Duration = Duration::from_secs(6);

struct Screen {
    connection: RustConnection,
    root: Window,
}

fn wrong(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}

impl Screen {
    fn open() -> io::Result<Self> {
        let (connection, number) = x11rb::connect(None).map_err(wrong)?;
        let root = connection.setup().roots[number].root;
        Ok(Self { connection, root })
    }

    fn atom(&self, name: &str) -> io::Result<u32> {
        let asked = self.connection.intern_atom(false, name.as_bytes());
        Ok(asked.map_err(wrong)?.reply().map_err(wrong)?.atom)
    }

    fn title(&self, window: Window) -> io::Result<String> {
        let modern = self.atom("_NET_WM_NAME")?;
        for name in [modern, AtomEnum::WM_NAME.into()] {
            let any = AtomEnum::ANY;
            let asked = self
                .connection
                .get_property(false, window, name, any, 0, 256);
            // It can close at any moment.
            if let Ok(found) = asked.map_err(wrong)?.reply()
                && !found.value.is_empty()
            {
                return Ok(String::from_utf8_lossy(&found.value).into_owned());
            }
        }
        Ok(String::new())
    }

    /// What somebody can look at, with its title. The one that got in front last comes first.
    fn windows(&self) -> io::Result<Vec<(Window, String)>> {
        let asked = self.connection.query_tree(self.root).map_err(wrong)?;
        let mut found = Vec::new();
        for window in asked.reply().map_err(wrong)?.children.into_iter().rev() {
            let state = self.connection.get_window_attributes(window);
            let size = self.connection.get_geometry(window).map_err(wrong)?;
            let (Ok(state), Ok(size)) = (state.map_err(wrong)?.reply(), size.reply()) else {
                continue;
            };
            let is_small = size.width < SMALLEST.0 || size.height < SMALLEST.1;
            let is_shown = state.map_state == MapState::VIEWABLE
                && state.class == WindowClass::INPUT_OUTPUT
                && !state.override_redirect;
            if is_shown && !is_small {
                found.push((window, self.title(window)?));
            }
        }
        Ok(found)
    }

    fn show(&self, window: Window) -> io::Result<()> {
        self.connection.unmap_window(window).map_err(wrong)?;
        self.sync()?;
        std::thread::sleep(Duration::from_millis(50));
        self.connection.map_window(window).map_err(wrong)?;
        let above = x11rb::protocol::xproto::ConfigureWindowAux::new()
            .stack_mode(x11rb::protocol::xproto::StackMode::ABOVE);
        self.connection
            .configure_window(window, &above)
            .map_err(wrong)?;
        self.sync()
    }

    fn has_keyboard(&self, window: Window) -> io::Result<bool> {
        let asked = self.connection.get_input_focus().map_err(wrong)?;
        let mut focus = asked.reply().map_err(wrong)?.focus;
        // It can be a part of the window. 0 and 1 stand for none and for whatever has the pointer.
        while focus > 1 && focus != self.root {
            if focus == window {
                return Ok(true);
            }
            let asked = self.connection.query_tree(focus).map_err(wrong)?;
            let Ok(place) = asked.reply() else {
                return Ok(false);
            };
            focus = place.parent;
        }
        Ok(false)
    }

    /// Waits until everything so far has happened.
    fn sync(&self) -> io::Result<()> {
        let asked = self.connection.get_input_focus().map_err(wrong)?;
        asked.reply().map_err(wrong)?;
        Ok(())
    }

    fn behind(&self, ours: &str) -> io::Result<Option<(Window, String)>> {
        let mut windows = self.windows()?.into_iter();
        Ok(windows.find(|(_, title)| title != ours))
    }
}

/// Puts the window with this title in front, and says whether there is one.
pub fn show_again(title: &str) -> io::Result<bool> {
    let screen = Screen::open()?;
    let windows = screen.windows()?;
    let Some(place) = windows.iter().position(|(_, other)| other == title) else {
        return Ok(false);
    };
    let window = windows[place].0;
    // What is in front may not be a window of X11, but then it has the keyboard too.
    if place > 0 || !screen.has_keyboard(window)? {
        screen.show(window)?;
    }
    Ok(true)
}

/// What else is open besides the window with the title `ours`.
pub fn behind(ours: &str) -> io::Result<Option<String>> {
    Ok(Screen::open()?.behind(ours)?.map(|(_, title)| title))
}

/// Whether the window with this title is what somebody looks at.
pub fn is_in_front(title: &str) -> io::Result<bool> {
    let windows = Screen::open()?.windows()?;
    Ok(windows.first().is_some_and(|(_, first)| first == title))
}

/// Puts that in front.
pub fn show_behind(ours: &str) -> io::Result<bool> {
    let screen = Screen::open()?;
    let Some((window, _)) = screen.behind(ours)? else {
        return Ok(false);
    };
    screen.show(window)?;
    Ok(true)
}

/// Asks it to close, and ends it if it doesn't.
pub fn close_behind(ours: &str) -> io::Result<bool> {
    let screen = Screen::open()?;
    let Some((window, _)) = screen.behind(ours)? else {
        return Ok(false);
    };
    let (protocols, close) = (
        screen.atom("WM_PROTOCOLS")?,
        screen.atom("WM_DELETE_WINDOW")?,
    );
    let please = ClientMessageEvent::new(32, window, protocols, [close, 0, 0, 0, 0]);
    let sent = screen
        .connection
        .send_event(false, window, EventMask::NO_EVENT, please);
    sent.map_err(wrong)?;
    screen.sync()?;
    let end = std::time::Instant::now() + CLOSING;
    while std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(200));
        if !screen.windows()?.iter().any(|(other, _)| *other == window) {
            return Ok(true);
        }
    }
    screen.connection.kill_client(window).map_err(wrong)?;
    screen.sync()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::wrapper::ConnectionExt as _;

    fn open_window(title: &str) -> (RustConnection, Window) {
        let (connection, number) = x11rb::connect(None).unwrap();
        let window = connection.generate_id().unwrap();
        let root = connection.setup().roots[number].root;
        let input = WindowClass::INPUT_OUTPUT;
        let look = Default::default();
        connection
            .create_window(0, window, root, 0, 0, 640, 480, 0, input, 0, &look)
            .unwrap();
        let (name, text) = (AtomEnum::WM_NAME, AtomEnum::STRING);
        let named = connection.change_property8(
            x11rb::protocol::xproto::PropMode::REPLACE,
            window,
            name,
            text,
            title.as_bytes(),
        );
        named.unwrap();
        connection.map_window(window).unwrap();
        connection.sync().unwrap();
        (connection, window)
    }

    /// Needs an X server without a window manager: `xvfb-run cargo test -p desktop -- --ignored`.
    #[test]
    #[ignore = "needs a screen of its own"]
    fn the_home_button_goes_to_media_center_and_back() {
        let _ours = open_window("Media Center");
        assert_eq!(behind("Media Center").unwrap(), None);
        assert!(!show_behind("Media Center").unwrap());
        let _game = open_window("Game");
        let front = || Screen::open().unwrap().windows().unwrap()[0].1.clone();
        assert_eq!(front(), "Game");
        assert!(show_again("Media Center").unwrap());
        assert_eq!(front(), "Media Center");
        assert_eq!(behind("Media Center").unwrap().as_deref(), Some("Game"));
        assert!(show_behind("Media Center").unwrap());
        assert_eq!(front(), "Game");
        // It doesn't listen, so this ends it.
        assert!(close_behind("Media Center").unwrap());
        assert_eq!(front(), "Media Center");
        assert!(!show_again("Other").unwrap());
    }
}
