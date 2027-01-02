//! A window with the real page of a store, for a person with a controller on the sofa. The person signs in, looks
//! at the cart and pays there, on the store's own pages. This program never reads what they type.
//!
//! The upper part is the store. The bar below is ours: it always names the site that is open, and holds the
//! keyboard. The controller moves the system's own pointer and types with the system's own keys, so that every
//! page works, also the parts that belong to a bank.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod games;
mod pad;
mod visit;

use std::cell::Cell;
use std::io::BufRead;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use enigo::{Axis, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use serde::Deserialize;
use serde_json::json;
use tao::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Fullscreen, Window, WindowBuilder};
use visit::{Visit, host, may_open};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, WebContext, WebView, WebViewBuilder,
};

/// Parts of the window's height.
const BAR: f64 = 0.085;
const BAR_WITH_KEYS: f64 = 0.46;
/// Pages look as they do in a window of this width, so that they can be read from the sofa.
const PAGE_WIDTH: f64 = 1280.0;
/// Widths of the window per second, with the stick at its edge.
const POINTER_SPEED: f64 = 0.65;
const SCROLL_SPEED: f64 = 14.0;
/// A page needs a moment to put the cursor into a field.
const AFTER_CLICK: Duration = Duration::from_millis(150);
/// A busy page needs a moment to say what a press chose.
const AFTER_PRESS: Duration = Duration::from_secs(2);
/// A person needs time to enter a date.
const AGE_CHECK: Duration = Duration::from_mins(5);
/// Steam says at once which games an account has, and the first page can take a while.
const COUNTING: Duration = Duration::from_secs(50);
/// The store's page never came, or never said anything.
const GIVE_UP: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Press(&'static str),
    Sticks { pointer: (f32, f32), scroll: f32 },
}

#[derive(Debug)]
enum News {
    Input(Input),
    Page(FromPage),
    Bar(FromBar),
    Opens(String),
    Shows(String),
    Loaded(String),
    /// The address that this visit was for.
    Arrived(String),
}

/// Presses count only while people see this window.
#[cfg(not(windows))]
fn is_in_front(window: &Window) -> bool {
    window.is_focused()
}

/// The page inside has a window of its own there. While that has the keyboard, ours says that it has no focus.
#[cfg(windows)]
fn is_in_front(window: &Window) -> bool {
    use tao::platform::windows::WindowExtWindows;

    winsafe::HWND::GetForegroundWindow().is_some_and(|front| front.ptr() as isize == window.hwnd())
}

/// A page can send these too, so they count only where they fit what the person just did.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum FromPage {
    /// Where the next control is, as parts of the page's width and height.
    At(f64, f64),
    /// The last click led into a text field.
    Field,
    /// It led into a part of the page that belongs to another site, such as a bank.
    Frame,
    /// Nothing special is there, so a click does it.
    Click,
    /// What a list offers, and which one is chosen.
    List(Vec<String>, i64),
    Cart(String),
    /// How asking for the games of the account goes, what came of it, and the same word.
    Games(String, String, String),
    /// A key of a remote, and the word that only our own script knows.
    Press(String, String),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum FromBar {
    Text(String),
    /// `backspace`, `tab`, `enter` or `close`.
    Key(String),
    /// One of a list.
    Pick(u32),
}

/// Where the arrows go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Page,
    Keyboard,
    /// The bar shows what a list on the page offers.
    List,
}

struct Store {
    visit: Visit,
    window: Window,
    page: WebView,
    bar: WebView,
    hands: Option<Enigo>,
    mode: Mode,
    /// Until the game is in the cart.
    adding: Option<Instant>,
    pointer: (f64, f64),
    scrolled: f64,
    /// How long the page may answer a press.
    chooses: Option<Instant>,
    /// The word that `page.js` sends along with a key.
    word: String,
    /// When to ask what the last click opened.
    asks: Option<Instant>,
    /// How long its answer counts.
    listens: Option<Instant>,
    moved: Instant,
    /// Then this closes, whether or not Steam said which games there are.
    ends: Option<Instant>,
}

fn main() -> ExitCode {
    let visit = match Visit::read(std::env::args().skip(1)) {
        Ok(visit) => visit,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    match open(visit) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("store-window: {error}");
            ExitCode::FAILURE
        }
    }
}

fn open(visit: Visit) -> Result<(), Box<dyn std::error::Error>> {
    let mut events = EventLoopBuilder::<News>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(visit.store.name())
        .with_inner_size(LogicalSize::new(1280.0, 720.0))
        .with_visible(!visit.is_hidden)
        .with_fullscreen((!visit.is_hidden).then_some(Fullscreen::Borderless(None)))
        .build(&events)?;
    std::fs::create_dir_all(&visit.profile)?;
    let mut context = WebContext::new(Some(visit.profile.clone()));
    let layer = Layer::new(&window)?;
    let mut word = [0; 16];
    getrandom::fill(&mut word)?;
    let word: String = word.iter().map(|byte| format!("{byte:02x}")).collect();

    let send = events.create_proxy();
    let (heard, opens, loads) = (send.clone(), send.clone(), send.clone());
    let (popup, arrives, until) = (send.clone(), send.clone(), visit.until.clone());
    let (page_area, bar_area) = areas(&window, BAR);
    let page = WebViewBuilder::new_with_web_context(&mut context)
        .with_id("page")
        .with_bounds(page_area)
        .with_url(visit.page.as_ref().unwrap_or(&visit.cart))
        .with_initialization_script_for_main_only(
            include_str!("page.js").replace("WORD", &word),
            true,
        )
        .with_ipc_handler(move |message| {
            if let Ok(news) = serde_json::from_str(message.body()) {
                let _ = heard.send_event(News::Page(news));
            }
        })
        .with_navigation_handler(move |address| {
            if until
                .as_ref()
                .is_some_and(|until| address.starts_with(until))
            {
                let _ = arrives.send_event(News::Arrived(address));
                return false;
            }
            may_open(&address)
        })
        // The window has room for one page, so a new one takes its place.
        .with_new_window_req_handler(move |address, _| {
            if may_open(&address) {
                let _ = popup.send_event(News::Opens(address));
            }
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_on_page_load_handler(move |event, address| {
            let news = match event {
                PageLoadEvent::Started => News::Shows(address),
                PageLoadEvent::Finished => News::Loaded(address),
            };
            let _ = loads.send_event(news);
        });
    let page = layer.add(page, &window)?;
    let bar = WebViewBuilder::new()
        .with_id("bar")
        .with_bounds(bar_area)
        .with_html(include_str!("bar.html"))
        .with_focused(false)
        .with_navigation_handler(is_ours())
        .with_ipc_handler(move |message| {
            if let Ok(news) = serde_json::from_str(message.body()) {
                let _ = opens.send_event(News::Bar(news));
            }
        });
    let bar = layer.add(bar, &window)?;

    let hands = Enigo::new(&Settings::default());
    if let Err(error) = &hands {
        eprintln!("store-window: the pointer can't be moved: {error}");
    }
    listen(&visit, send);
    let size = window.inner_size();
    let mut store = Store {
        adding: visit.script().is_some().then(Instant::now),
        ends: visit.is_hidden.then(|| Instant::now() + COUNTING),
        visit,
        window,
        page,
        bar,
        hands: hands.ok(),
        mode: Mode::Page,
        pointer: (f64::from(size.width) / 2.0, f64::from(size.height) / 3.0),
        scrolled: 0.0,
        asks: None,
        chooses: None,
        word,
        listens: None,
        moved: Instant::now(),
    };
    store.zoom();
    if !store.visit.is_hidden {
        store.page.focus()?;
        store.window.set_focus();
    }
    use tao::platform::run_return::EventLoopExtRunReturn;
    events.run_return(move |event, _, flow| {
        let result = match event {
            Event::UserEvent(news) => store.hear(news, flow),
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    *flow = ControlFlow::Exit;
                    Ok(())
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    store.zoom();
                    store.arrange()
                }
                WindowEvent::Focused(true) => store.page.focus(),
                _ => Ok(()),
            },
            _ => Ok(()),
        };
        if let Err(error) = result.and_then(|()| store.keep_time()) {
            eprintln!("store-window: {error}");
        }
        if store.ends.is_some_and(|end| end <= Instant::now()) {
            *flow = ControlFlow::Exit;
        }
        if *flow != ControlFlow::Exit {
            *flow = store.next_look();
        }
    });
    Ok(())
}

/// The bar shows one document of ours, and nothing can lead it elsewhere.
fn is_ours() -> impl Fn(String) -> bool {
    let shown = Cell::new(false);
    move |_| !shown.replace(true)
}

fn listen(visit: &Visit, send: EventLoopProxy<News>) {
    if visit.reads_input {
        let send = send.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let input = Input::Press(line.leak());
                if send.send_event(News::Input(input)).is_err() {
                    return;
                }
            }
        });
    }
    std::thread::spawn(move || pad::listen(|input| send.send_event(News::Input(input)).is_ok()));
}

/// Where the page and the bar go.
fn areas(window: &Window, bar: f64) -> (Rect, Rect) {
    let size: LogicalSize<f64> = window.inner_size().to_logical(window.scale_factor());
    let page = (size.height * (1.0 - bar)).round();
    let area = |top: f64, height: f64| Rect {
        position: LogicalPosition::new(0.0, top).into(),
        size: LogicalSize::new(size.width, height).into(),
    };
    (area(0.0, page), area(page, size.height - page))
}

impl Store {
    fn hear(&mut self, news: News, flow: &mut ControlFlow) -> wry::Result<()> {
        match news {
            News::Input(Input::Press(input)) => self.press(input, flow),
            News::Input(Input::Sticks { pointer, scroll }) => self.sticks(pointer, scroll),
            News::Page(news) => self.page_says(news, flow),
            News::Bar(news) => self.bar_says(news),
            News::Opens(address) => self.page.load_url(&address),
            // A page can be used long before all of it is there.
            News::Shows(address) => self.bar_does("where", host(&address)),
            News::Loaded(address) => self.loaded(&address),
            News::Arrived(address) => {
                println!("{address}");
                *flow = ControlFlow::Exit;
                Ok(())
            }
        }
    }

    /// Input goes to whatever is in front, so there is none while that is another program.
    fn press(&mut self, input: &str, flow: &mut ControlFlow) -> wry::Result<()> {
        if !is_in_front(&self.window) {
            return Ok(());
        }
        if input == "menu" && self.mode == Mode::Page {
            *flow = ControlFlow::Exit;
            return Ok(());
        }
        match self.mode {
            Mode::Page => self.press_page(input, flow),
            Mode::Keyboard => {
                let key = match input {
                    // Through the keyboard, so that a letter pressed just before still counts.
                    "back" => "close",
                    "x" => "backspace",
                    "y" => " ",
                    "lb" => "shift",
                    "rb" => "signs",
                    "menu" => "enter",
                    other => other,
                };
                self.bar_does("press", key)
            }
            Mode::List => match input {
                "back" => self.type_here(false),
                other => self.bar_does("press", other),
            },
        }
    }

    fn press_page(&mut self, input: &str, flow: &mut ControlFlow) -> wry::Result<()> {
        match input {
            "up" | "down" | "left" | "right" => self.page_does("step", &json!(input)),
            "ok" => {
                self.chooses = Some(Instant::now() + AFTER_PRESS);
                self.page_does("choose", &json!(null))
            }
            "back" => {
                self.adding = None;
                if self.page.can_go_back()? {
                    self.page.go_back()
                } else {
                    *flow = ControlFlow::Exit;
                    Ok(())
                }
            }
            "x" => self.type_here(true),
            "y" => {
                self.adding = None;
                self.page.load_url(&self.visit.cart)
            }
            "lb" => self.page_does("page", &json!(-1)),
            "rb" => self.page_does("page", &json!(1)),
            _ => Ok(()),
        }
    }

    fn page_says(&mut self, news: FromPage, flow: &mut ControlFlow) -> wry::Result<()> {
        match news {
            FromPage::At(x, y) => {
                let (width, height) = self.page_size();
                self.pointer = (x.clamp(0.0, 1.0) * width, y.clamp(0.0, 1.0) * height);
                self.point();
                Ok(())
            }
            // One answer for each press. A page does not choose by itself.
            FromPage::Click if self.is_chosen() && is_in_front(&self.window) => {
                self.with_hands(|hands| hands.button(enigo::Button::Left, Direction::Click));
                self.asks = Some(Instant::now() + AFTER_CLICK);
                Ok(())
            }
            FromPage::List(labels, chosen) if self.is_chosen() => {
                self.mode = Mode::List;
                self.arrange()?;
                self.bar_does("list", json!([labels, chosen]))
            }
            FromPage::Click | FromPage::List(..) => Ok(()),
            FromPage::Frame if self.mode == Mode::Page => self.note("Press X to type here."),
            FromPage::Frame => Ok(()),
            FromPage::Field if self.listens.take().is_some_and(|end| Instant::now() < end) => {
                self.type_here(true)
            }
            FromPage::Field => Ok(()),
            FromPage::Cart(result) => self.cart(&result),
            FromPage::Games(.., word) if word != self.word => Ok(()),
            FromPage::Games(news, answer, _) => {
                self.games(&news, &answer, flow);
                Ok(())
            }
            FromPage::Press(_, word) if word != self.word => Ok(()),
            FromPage::Press(input, _) => match input.as_str() {
                "ok" => self.press("ok", flow),
                "back" => self.press("back", flow),
                _ => Ok(()),
            },
        }
    }

    /// Says it on the standard output: `{"games": […]}`, or `{"games": null}` when nobody is signed in.
    fn games(&mut self, news: &str, answer: &str, flow: &mut ControlFlow) {
        if news == "begins" {
            // The person is done here.
            self.window.set_visible(false);
            self.ends = Some(Instant::now() + COUNTING);
            return;
        }
        let games = BASE64_STANDARD.decode(answer).ok();
        match games.and_then(|games| games::read(&games)) {
            _ if news == "nobody" => println!("{}", json!({"games": null})),
            Some(games) if news == "owned" => println!("{}", json!({"games": games})),
            _ => eprintln!("store-window: Steam did not say which games there are"),
        }
        *flow = ControlFlow::Exit;
    }

    /// Whether the person just pressed the button for what the page says now.
    fn is_chosen(&mut self) -> bool {
        let is_pressed = self.chooses.take().is_some_and(|end| Instant::now() < end);
        is_pressed && self.mode == Mode::Page
    }

    fn cart(&mut self, result: &str) -> wry::Result<()> {
        if self.adding.is_none() {
            return Ok(());
        }
        let store = self.visit.store.name();
        self.adding = None;
        match result {
            "added" => {
                self.note(&format!("Added to your {store} cart."))?;
                self.page.load_url(&self.visit.cart)
            }
            "owned" => self.note(&format!("You own this on {store} already.")),
            // The page of the game comes again after that.
            "age" => {
                self.adding = Some(Instant::now() + AGE_CHECK);
                self.note(&format!("{store} asks for your age first."))
            }
            _ => self.note("Choose the button for the cart on this page."),
        }
    }

    fn bar_says(&mut self, news: FromBar) -> wry::Result<()> {
        let wanted = match news {
            FromBar::Pick(_) => Mode::List,
            _ => Mode::Keyboard,
        };
        if self.mode != wanted || !is_in_front(&self.window) {
            return Ok(());
        }
        match news {
            FromBar::Pick(index) => {
                self.type_here(false)?;
                self.page_does("pick", &json!(index))
            }
            FromBar::Text(text) => {
                self.with_hands(|hands| hands.text(&text));
                Ok(())
            }
            FromBar::Key(key) => {
                match key.as_str() {
                    "backspace" => self.key(Key::Backspace),
                    "tab" => self.key(Key::Tab),
                    "enter" => {
                        self.key(Key::Return);
                        return self.type_here(false);
                    }
                    _ => return self.type_here(false),
                }
                Ok(())
            }
        }
    }

    fn loaded(&mut self, address: &str) -> wry::Result<()> {
        self.bar_does("where", host(address))?;
        if let Some(script) = self.visit.games_script(address, &self.word) {
            return self.page.evaluate_script(&script);
        }
        if self.adding.is_none() {
            return Ok(());
        }
        match self.visit.script() {
            Some(script) if self.visit.is_page(address) => {
                let store = self.visit.store.name();
                self.note(&format!("Adding it to your {store} cart."))?;
                self.page.evaluate_script(&script)
            }
            // A store can go there by itself, before its page says that the game was added.
            Some(_) if self.visit.is_cart(address) => {
                let store = self.visit.store.name();
                self.adding = None;
                self.note(&format!("Added to your {store} cart."))
            }
            Some(_) if address.contains("/agecheck/") => self.cart("age"),
            _ => Ok(()),
        }
    }

    fn sticks(&mut self, pointer: (f32, f32), scroll: f32) -> wry::Result<()> {
        // The first move after a rest counts as one frame.
        let seconds = self.moved.elapsed().as_secs_f64().min(0.03);
        self.moved = Instant::now();
        if !is_in_front(&self.window) || self.mode != Mode::Page {
            return Ok(());
        }
        if pointer != (0.0, 0.0) {
            let (width, height) = self.page_size();
            let step = width * POINTER_SPEED * seconds;
            self.pointer.0 = (self.pointer.0 + f64::from(pointer.0) * step).clamp(0.0, width - 1.0);
            self.pointer.1 =
                (self.pointer.1 + f64::from(pointer.1) * step).clamp(0.0, height - 1.0);
            self.point();
            let place = format!("{}, {}", self.pointer.0 / width, self.pointer.1 / height);
            self.page
                .evaluate_script(&format!("window.mediaCenter?.pointer({place})"))?;
        }
        self.scrolled += f64::from(scroll) * SCROLL_SPEED * seconds;
        let lines = self.scrolled.trunc();
        if lines != 0.0 {
            self.scrolled -= lines;
            self.with_hands(|hands| hands.scroll(lines as i32, Axis::Vertical));
        }
        Ok(())
    }

    /// Opens or closes the keyboard. The page gets smaller, so its field stays in view.
    fn type_here(&mut self, open: bool) -> wry::Result<()> {
        self.mode = if open { Mode::Keyboard } else { Mode::Page };
        self.arrange()?;
        self.bar_does("typing", open)?;
        // Nothing else takes the keyboard from the page. On Windows, asking for it again can lose a key that is
        // still on its way.
        if open {
            self.page.focus()?;
        }
        self.asks = None;
        // The field may be behind the keyboard now.
        self.page_does("clicked", &json!(null))
    }

    fn arrange(&self) -> wry::Result<()> {
        let bar = match self.mode {
            Mode::Page => BAR,
            Mode::Keyboard | Mode::List => BAR_WITH_KEYS,
        };
        let (page, below) = areas(&self.window, bar);
        self.page.set_bounds(page)?;
        self.bar.set_bounds(below)
    }

    fn zoom(&self) {
        let size: LogicalSize<f64> = self
            .window
            .inner_size()
            .to_logical(self.window.scale_factor());
        // It only looks smaller without.
        let _ = self.page.zoom((size.width / PAGE_WIDTH).max(1.0));
    }

    /// In real pixels, like the pointer.
    fn page_size(&self) -> (f64, f64) {
        let size: Option<PhysicalSize<f64>> = self
            .page
            .bounds()
            .ok()
            .map(|bounds| bounds.size.to_physical(self.window.scale_factor()));
        let size = size.unwrap_or_else(|| self.window.inner_size().cast());
        (size.width.max(2.0), size.height.max(2.0))
    }

    fn point(&mut self) {
        if !is_in_front(&self.window) {
            return;
        }
        let Ok(corner) = self.window.inner_position() else {
            return;
        };
        let place = PhysicalPosition::new(
            f64::from(corner.x) + self.pointer.0,
            f64::from(corner.y) + self.pointer.1,
        );
        // macOS counts in points.
        let scale = if cfg!(target_os = "macos") {
            self.window.scale_factor()
        } else {
            1.0
        };
        let (x, y) = ((place.x / scale) as i32, (place.y / scale) as i32);
        self.with_hands(|hands| hands.move_mouse(x, y, Coordinate::Abs));
    }

    fn key(&mut self, key: Key) {
        self.with_hands(|hands| hands.key(key, Direction::Click));
    }

    fn with_hands(&mut self, act: impl FnOnce(&mut Enigo) -> enigo::InputResult<()>) {
        // The error can hold what was typed, so it is not written down.
        if let Some(hands) = &mut self.hands
            && act(hands).is_err()
        {
            eprintln!("store-window: the system refused a press");
        }
    }

    fn note(&self, text: &str) -> wry::Result<()> {
        self.bar_does("note", text)
    }

    fn page_does(&self, what: &str, with: &serde_json::Value) -> wry::Result<()> {
        self.page
            .evaluate_script(&format!("window.mediaCenter?.{what}({with})"))
    }

    fn bar_does(&self, what: &str, with: impl Into<serde_json::Value>) -> wry::Result<()> {
        let with: serde_json::Value = with.into();
        self.bar
            .evaluate_script(&format!("window.bar?.{what}({with})"))
    }

    /// Does what is due.
    fn keep_time(&mut self) -> wry::Result<()> {
        let now = Instant::now();
        if self.asks.is_some_and(|at| at <= now) {
            self.asks = None;
            if self.mode == Mode::Page {
                self.listens = Some(now + 4 * AFTER_CLICK);
                self.page_does("clicked", &json!(null))?;
            }
        }
        if self.adding.is_some_and(|since| since.elapsed() > GIVE_UP) {
            self.adding = None;
            self.note("Choose the button for the cart on this page.")?;
        }
        Ok(())
    }

    fn next_look(&self) -> ControlFlow {
        let gives_up = self.adding.map(|since| since + GIVE_UP + AFTER_CLICK);
        let next = self.asks.into_iter().chain(gives_up).chain(self.ends);
        match next.min() {
            Some(next) => ControlFlow::WaitUntil(next),
            None => ControlFlow::Wait,
        }
    }
}

/// Holds both parts of the window. Only GTK needs something of its own for that.
struct Layer {
    #[cfg(target_os = "linux")]
    fixed: gtk::Fixed,
}

impl Layer {
    #[cfg(target_os = "linux")]
    fn new(window: &Window) -> Result<Self, Box<dyn std::error::Error>> {
        use gtk::prelude::{BoxExt, WidgetExt};
        use tao::platform::unix::WindowExtUnix;
        let fixed = gtk::Fixed::new();
        let all = window.default_vbox().ok_or("the window has no room")?;
        all.pack_start(&fixed, true, true, 0);
        fixed.show_all();
        Ok(Self { fixed })
    }

    #[cfg(not(target_os = "linux"))]
    fn new(_: &Window) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {})
    }

    #[cfg(target_os = "linux")]
    fn add(&self, view: WebViewBuilder<'_>, _: &Window) -> wry::Result<WebView> {
        use wry::WebViewBuilderExtUnix;
        view.build_gtk(&self.fixed)
    }

    #[cfg(not(target_os = "linux"))]
    fn add(&self, view: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
        view.build_as_child(window)
    }
}
