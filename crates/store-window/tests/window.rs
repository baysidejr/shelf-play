//! The real window on a stand-in for a store, used with the buttons of a controller. Needs a display, so
//! `tools/check.sh` runs it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Looks like a page of GOG to the script that presses its button.
const GAME: &str = r#"<!DOCTYPE html><title>Steel Sky</title><h1>Beneath a Steel Sky</h1>
<button class="cart-button">Add to cart</button>
<button class="cart-button cart-button--in-cart" style="display: none">Check out now</button>
<script>
  const [add, done] = document.querySelectorAll('button');
  add.onclick = () => { fetch('/heard?added'); add.style.display = 'none'; done.style.display = ''; };
</script>"#;

/// The part of a bank is on another site, as in a real store.
const CART: &str = r#"<!DOCTYPE html><title>Cart</title>
<style>input, select, button { font: 20px sans-serif; display: block; margin: 12px }</style>
<h1>Your cart</h1><input id="mail" type="email"><select id="way"><option>Card<option>PayPal</select>
<iframe src="http://127.0.0.1:BANK/" style="border: 0; width: 400px; height: 60px"></iframe>
<button onclick="fetch('/heard?paid=' + mail.value + ',' + way.value)">Pay</button>
<a href="steam://run/12">Another program</a>
<script>fetch('/heard?cart')</script>"#;

const BANK: &str = r#"<!DOCTYPE html><style>body { margin: 0 } input { font: 20px sans-serif; width: 380px; height: 50px }</style>
<input id="card"><script>card.oninput = () => fetch('/heard?card=' + card.value)</script>"#;

/// A page of Steam, for somebody whose sign-in has to be renewed, and after that.
const SIGNED_IN: &str = r#"<!DOCTYPE html><title>Steam</title>
<script>var g_AccountID = document.cookie.includes('pass=') ? 42 : 0;</script>"#;

/// Says what a page can say to the window, without anybody pressing a button.
const PUSHY: &str = r#"<!DOCTYPE html><title>Pushy</title>
<button style="position: fixed; left: 100px; top: 100px; width: 300px; height: 200px"
  onclick="fetch('/heard?clicked=' + presses)">Buy</button>
<script>
  let presses = 0;
  const tell = (news) => window.ipc.postMessage(JSON.stringify(news));
  setTimeout(() => {
    tell({at: [250 / innerWidth, 200 / innerHeight]});
    tell('click');
    tell({press: ['ok', 'WORD']});
    tell({press: 'ok'});
    setTimeout(() => { presses = 1; fetch('/heard?ready'); }, 2000);
  }, 1000);
</script>"#;

fn answer(mut stream: TcpStream, bank: u16, heard: &Sender<String>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut lines = reader.by_ref().lines();
    let first = lines.next().unwrap_or(Ok(String::new()))?;
    let mut length = 0;
    while let Some(Ok(line)) = lines.next()
        && !line.is_empty()
    {
        if let Some(("content-length", value)) = line.to_lowercase().split_once(": ") {
            length = value.parse().unwrap();
        }
    }
    // Closing with a part of it unread can cut off the answer.
    reader.read_exact(&mut vec![0; length])?;
    let path = first.split(' ').nth(1).unwrap_or("").to_owned();
    let page = match path.as_str() {
        "/game" => GAME.to_owned(),
        "/steam-sign-in" => {
            "<button onclick=\"location = '/let-in-as-42'\">Sign in</button>".to_owned()
        }
        "/sign-in" => "<button onclick=\"location = '/let-in'\">Sign in</button>".to_owned(),
        "/done" | "/done?code=ab-1" => "<script>fetch('/heard?shown')</script>".to_owned(),
        "/steam" | "/about" => SIGNED_IN.to_owned(),
        "/renew" => format!(
            r#"{{"success": true, "login_url": "http://{}/let-in-again", "auth": "a"}}"#,
            stream.local_addr()?
        ),
        "/no-renewal" => r#"{"success": false}"#.to_owned(),
        "/let-in-again" => r#"{"result": 1}"#.to_owned(),
        "/pushy" => PUSHY.to_owned(),
        "/cart" => CART.replace("BANK", &bank.to_string()),
        "/" => BANK.to_owned(),
        _ => String::new(),
    };
    if let Some((_, what)) = path.split_once("/heard?") {
        let _ = heard.send(what.to_owned());
    }
    // The account 42, with its titles and the free games.
    if path == "/um/Player/GetOwnedGames/?input_protobuf_encoded=CKqAgICQgICIARABGAE%3D" {
        let games = b"\x08\x01\x12\x08\x08\x0a\x12\x04Tide";
        let first = "HTTP/1.1 200 OK\r\nX-eresult: 1\r\nContent-Length: ";
        write!(
            stream,
            "{first}{}\r\nConnection: close\r\n\r\n",
            games.len()
        )?;
        return stream.write_all(games);
    }
    if path == "/let-in-as-42" {
        let back = "HTTP/1.1 302 Found\r\nLocation: /steam\r\nSet-Cookie: pass=1; Max-Age=9999\r\nContent-Length: 0\r\n\r\n";
        return stream.write_all(back.as_bytes());
    }
    if path == "/let-in" {
        let back = "HTTP/1.1 302 Found\r\nLocation: /done?code=ab-1\r\nContent-Length: 0\r\n\r\n";
        return stream.write_all(back.as_bytes());
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
        if path == "/let-in-again" {
            "Set-Cookie: pass=1\r\n"
        } else {
            ""
        },
        page.len()
    )
}

/// Answers until the test ends.
fn serve(bank: u16, heard: &Sender<String>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let heard = heard.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let heard = heard.clone();
            std::thread::spawn(move || answer(stream, bank, &heard));
        }
    });
    port
}

/// Two windows would take the pointer from each other.
static SCREEN: Mutex<()> = Mutex::new(());

struct Window(Child);

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Window {
    fn press_at_once(&mut self, inputs: &str) {
        let lines = inputs.replace(' ', "\n") + "\n";
        let window = self.0.stdin.as_mut().unwrap();
        window.write_all(lines.as_bytes()).unwrap();
    }

    fn press(&mut self, inputs: &str) {
        for input in inputs.split(' ') {
            writeln!(self.0.stdin.as_mut().unwrap(), "{input}").unwrap();
            // As fast as a person, so the page gets to answer.
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

#[track_caller]
fn wait_for(heard: &Receiver<String>, expected: &str) {
    let end = Instant::now() + Duration::from_secs(30);
    let mut others = Vec::new();
    while let Ok(what) = heard.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if what == expected {
            return;
        }
        others.push(what);
    }
    panic!("the store never heard {expected}, only {others:?}");
}

#[test]
#[ignore = "needs a display"]
fn a_page_does_not_click_by_itself() {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let (tell, heard) = channel();
    let port = serve(0, &tell);
    let name = format!("pushy-{}", std::process::id());
    let profile = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut window = Window(
        Command::new(env!("CARGO_BIN_EXE_store-window"))
            .args(["--store", "gog", "--read-input"])
            .args(["--cart", &format!("http://127.0.0.1:{port}/pushy")])
            .arg("--profile")
            .arg(&profile)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    // The first window on a fresh computer once took longer than 30 seconds to open.
    let next = || heard.recv_timeout(Duration::from_secs(90)).unwrap();
    assert_eq!(next(), "ready");
    window.press("ok");
    assert_eq!(next(), "clicked=1");
    drop(window);
    let _ = std::fs::remove_dir_all(profile);
}

#[test]
#[ignore = "needs a display"]
fn a_sign_in_ends_with_the_address_that_it_was_for() {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let (tell, heard) = channel();
    let store = format!("http://127.0.0.1:{}", serve(0, &tell));
    let name = format!("sign-in-{}", std::process::id());
    let profile = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut window = Window(
        Command::new(env!("CARGO_BIN_EXE_store-window"))
            .args(["--store", "gog", "--read-input"])
            .args(["--cart", &format!("{store}/sign-in")])
            .args(["--until", &format!("{store}/done")])
            .arg("--profile")
            .arg(&profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    std::thread::sleep(Duration::from_secs(3));
    window.press("down ok");
    let mut said = String::new();
    let mut output = BufReader::new(window.0.stdout.take().unwrap());
    output.read_line(&mut said).unwrap();
    assert_eq!(said.trim(), format!("{store}/done?code=ab-1"));
    assert!(window.0.wait().unwrap().success());
    assert!(heard.try_recv().is_err(), "that page is not shown");
    drop(window);
    let _ = std::fs::remove_dir_all(profile);
}

#[test]
#[ignore = "needs a display"]
fn somebody_buys_a_game_with_a_controller() {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let (tell, heard) = channel();
    let bank = serve(0, &tell);
    let port = serve(bank, &tell);
    let name = format!("profile-{}", std::process::id());
    let profile = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let store = format!("http://127.0.0.1:{port}");
    let mut window = Window(
        Command::new(env!("CARGO_BIN_EXE_store-window"))
            .args(["--store", "gog", "--item", "7", "--read-input"])
            .args(["--page", &format!("{store}/game")])
            .args(["--cart", &format!("{store}/cart")])
            .arg("--profile")
            .arg(&profile)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    wait_for(&heard, "added");
    wait_for(&heard, "cart");
    std::thread::sleep(Duration::from_secs(1));

    // The first field, with "q" and "a" from the keyboard on the screen.
    window.press("down ok");
    std::thread::sleep(Duration::from_millis(500));
    window.press("ok down");
    // Faster than the keyboard answers.
    window.press_at_once("ok back");
    std::thread::sleep(Duration::from_millis(500));
    // The list is ours too, and PayPal is its second row.
    window.press("down ok down ok");
    // The bank's field.
    window.press("down ok x up ok");
    wait_for(&heard, "card=1");
    window.press("back down ok");
    wait_for(&heard, "paid=qa,PayPal");
    // Nothing else opens, and Menu goes back to the TV app.
    window.press("down ok menu");
    let end = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = window.0.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < end, "the window is still there");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success());
    let _ = std::fs::remove_dir_all(profile);
}

/// What the window says about the games of an account at Steam.
fn games(store: &str, page: &str, renew: &str, is_hidden: bool) -> String {
    let name = format!("games-{}{}", std::process::id(), renew.replace('/', "-"));
    let profile = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    // Media Center keeps the cookies elsewhere, and there are none before the first sign-in.
    let cookies = {
        let cookies = profile.with_extension("cookies");
        std::fs::create_dir_all(&profile).unwrap();
        std::os::unix::fs::symlink(&cookies, profile.join("cookies")).unwrap();
        cookies
    };
    let mut window = Window(
        Command::new(env!("CARGO_BIN_EXE_store-window"))
            .args(["--store", "steam", "--read-input"])
            .args(["--cart", &format!("{store}{page}")])
            .args(["--games", &format!("{store}{renew}")])
            .args(is_hidden.then_some("--hidden"))
            .arg("--profile")
            .arg(&profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    if !is_hidden {
        std::thread::sleep(Duration::from_secs(3));
        window.press("down ok");
    }
    let mut said = String::new();
    let mut output = BufReader::new(window.0.stdout.take().unwrap());
    output.read_line(&mut said).unwrap();
    assert!(window.0.wait().unwrap().success());
    drop(window);
    let link = std::fs::symlink_metadata(profile.join("cookies")).unwrap();
    assert!(link.is_symlink(), "the window put a file in its place");
    if !is_hidden {
        let kept = std::fs::read_to_string(&cookies).unwrap();
        assert!(kept.contains("pass\t1"), "{kept}");
    }
    let _ = std::fs::remove_file(cookies);
    let _ = std::fs::remove_dir_all(profile);
    said.trim().to_owned()
}

#[test]
#[ignore = "needs a display"]
fn steam_says_which_games_somebody_has() {
    let _screen = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let (tell, _heard) = channel();
    let store = format!("http://127.0.0.1:{}", serve(0, &tell));
    let tide = r#"{"games":[{"id":"10","title":"Tide"}]}"#;
    assert_eq!(games(&store, "/steam-sign-in", "/none", false), tide);
    // A day later, and after the sign-in ended for good.
    assert_eq!(games(&store, "/about", "/renew", true), tide);
    assert_eq!(
        games(&store, "/about", "/no-renewal", true),
        r#"{"games":null}"#
    );
}
