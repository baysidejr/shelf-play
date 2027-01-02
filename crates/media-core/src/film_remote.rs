//! Lets a controller reach VLC, which has no idea of controllers. Without this nobody gets past the menu of a
//! disc. VLC takes its own keys by name through a socket.

use std::io::{self, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use desktop::{Press, follow_controllers, is_in_front};

use crate::home;

pub struct FilmRemote {
    socket: PathBuf,
    is_over: Arc<AtomicBool>,
}

impl FilmRemote {
    /// `None` where there is no safe place for the socket.
    pub fn new() -> Option<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        // Only the owner can look in there.
        let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        Some(Self {
            socket: folder.join(format!("media-center-film-{}-{count}", std::process::id())),
            is_over: Arc::default(),
        })
    }

    /// What VLC has to be told.
    pub fn arguments(&self) -> [String; 3] {
        [
            "--extraintf=oldrc".into(),
            "--rc-fake-tty".into(),
            format!("--rc-unix={}", self.socket.display()),
        ]
    }

    /// Passes presses on until the film is over.
    pub fn follow(&self, has_menu: bool) {
        let (socket, is_over) = (self.socket.clone(), self.is_over.clone());
        std::thread::spawn(move || {
            let mut line = None;
            let over = || is_over.load(Ordering::Relaxed);
            let result = follow_controllers(over, |press| {
                // Somebody can go back to Media Center while the film goes on.
                let is_hidden = is_in_front(home::TITLE).unwrap_or(false);
                if let (false, Some(key)) = (is_hidden, key(press, has_menu)) {
                    send(&mut line, &socket, key);
                }
            });
            if let Err(error) = result {
                eprintln!("The controllers can't be followed: {error}");
            }
            let _ = std::fs::remove_file(socket);
        });
    }

    /// What to call when VLC has closed.
    pub fn end(&self) -> impl FnOnce() + Send + 'static {
        let is_over = self.is_over.clone();
        move || is_over.store(true, Ordering::Relaxed)
    }
}

/// VLC's name for what a button does. A film without a menu has other uses for some of them.
fn key(press: Press, has_menu: bool) -> Option<&'static str> {
    Some(match press {
        Press::Up if has_menu => "key-nav-up",
        Press::Down if has_menu => "key-nav-down",
        Press::Left if has_menu => "key-nav-left",
        Press::Right if has_menu => "key-nav-right",
        Press::A if has_menu => "key-nav-activate",
        Press::B | Press::Menu if has_menu => "key-disc-menu",
        Press::A | Press::X => "key-play-pause",
        Press::Left | Press::LeftBumper => "key-jump-short",
        Press::Right | Press::RightBumper => "key-jump+short",
        Press::Y => "key-subtitle-track",
        Press::Up | Press::Down | Press::B | Press::Menu => return None,
    })
}

/// Keeps the connection, because VLC takes one at a time.
fn send(line: &mut Option<UnixStream>, socket: &Path, key: &str) {
    for _ in 0..2 {
        if line.is_none() {
            *line = connect(socket).ok();
        }
        let Some(open) = line else { return };
        if writeln!(open, "key {key}").is_ok() {
            return;
        }
        *line = None;
    }
}

fn connect(socket: &Path) -> io::Result<UnixStream> {
    let open = UnixStream::connect(socket)?;
    open.set_write_timeout(Some(Duration::from_secs(1)))?;
    // It answers, and would wait if nobody read that.
    let mut answers = open.try_clone()?;
    std::thread::spawn(move || io::copy(&mut answers, &mut io::sink()));
    Ok(open)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixListener;

    use super::*;

    #[test]
    fn a_press_reaches_the_player() {
        assert_eq!(key(Press::A, true), Some("key-nav-activate"));
        assert_eq!(key(Press::A, false), Some("key-play-pause"));
        assert_eq!(key(Press::B, false), None);

        let socket = std::env::temp_dir().join(format!("film-remote-{}", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let mut line = None;
        // VLC may not listen yet.
        send(&mut line, &socket, "key-play-pause");
        let player = UnixListener::bind(&socket).unwrap();
        for key in ["key-nav-up", "key-nav-activate"] {
            send(&mut line, &socket, key);
        }
        let heard = BufReader::new(player.accept().unwrap().0).lines();
        let heard: Vec<_> = heard.take(2).map(Result::unwrap).collect();
        assert_eq!(heard, ["key key-nav-up", "key key-nav-activate"]);
        std::fs::remove_file(socket).unwrap();
    }
}
