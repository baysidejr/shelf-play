//! Tags on film and game cases. Zaparoo Core reads them, and this listens to it on this computer.
//! See <https://zaparoo.org/docs/core/api/>.
//!
//! A tag is only a key to look up. What it says about programs is never read, and a tap counts only
//! when it happens now: not when a tag was on the reader before the connection was there.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use broker::{Broker, Launcher};
use contracts::{LaunchRequest, LaunchState, TagNews, TagResult, TagTarget, TagsView};
use domain::Id;
use futures_util::{SinkExt, StreamExt};
use library::{Library, LibraryError, Origin, Refusal};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use crate::home::Home;
use crate::log::Log;

const PORT: u16 = 7497;
const TRY_AGAIN: Duration = Duration::from_secs(10);
/// How often it is asked whether it is still there.
const QUIET: Duration = Duration::from_secs(15);
/// Zaparoo finds its readers, and what already lies on them, in this time after it starts.
const SETTLING: Duration = Duration::from_secs(3);
/// For readers that never say that a tag was taken away.
const COOLDOWN: Duration = Duration::from_millis(1500);
/// The TV app asks for more time while its screen is open. After a crash of it, tags work again soon.
const TRYING: Duration = Duration::from_secs(60);
const PAIRING: Duration = Duration::from_secs(60);
/// After this a TV app that opens has nothing to do with the tap any more.
const FRESH: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum TagError {
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error("Zaparoo does not answer. Install it from zaparoo.org, and start it.")]
    NotConnected,
    #[error("That took too long. Start again.")]
    TooLate,
}

pub struct Tags {
    key: String,
    port: u16,
    connected: AtomicBool,
    pairing: Mutex<Option<Pairing>>,
    news: Mutex<Option<(TagNews, Instant)>>,
    /// Until then, taps start nothing.
    trying: Mutex<Option<Instant>>,
    log: Arc<Log>,
}

struct Pairing {
    target: TagTarget,
    until: Instant,
    /// A tag that starts something else already, until the owner decides.
    tag: Option<String>,
}

/// In `tags.json`, for a Zaparoo that listens somewhere else.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    port: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    #[serde(default)]
    uid: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    reader_id: String,
}

enum Heard {
    Tap(Token),
    /// With the reader, if Zaparoo says which one.
    Removed(Option<String>),
}

/// What lies on the readers, as far as it matters for the next tap.
#[derive(Default)]
struct Readers {
    settled: Option<Instant>,
    /// The last tag on each reader, and when it was last reported.
    tags: HashMap<String, (String, Instant)>,
    /// Whether Zaparoo has said so far that a tag was taken away.
    tells_removal: bool,
}

impl Readers {
    fn new(now: Instant) -> Self {
        Self {
            settled: Some(now + SETTLING),
            ..Self::default()
        }
    }

    /// Whether somebody just put this tag there.
    fn is_tap(&mut self, reader: &str, tag: &str, now: Instant) -> bool {
        let before = self
            .tags
            .insert(reader.to_owned(), (tag.to_owned(), now))
            .filter(|(last, _)| last == tag);
        if self.settled.is_some_and(|settled| now < settled) {
            return false;
        }
        match before {
            None => true,
            Some(_) if self.tells_removal => false,
            Some((_, seen)) => now - seen >= COOLDOWN,
        }
    }

    fn removed(&mut self, reader: Option<&str>) {
        self.tells_removal = true;
        match reader {
            Some(reader) => drop(self.tags.remove(reader)),
            None => self.tags.clear(),
        }
    }
}

impl Tags {
    pub fn open(data: &Path, log: Arc<Log>) -> std::io::Result<Self> {
        let port = match std::fs::read(data.join("tags.json")) {
            Ok(text) => serde_json::from_slice::<Settings>(&text)?.port,
            Err(error) if error.kind() == ErrorKind::NotFound => PORT,
            Err(error) => return Err(error),
        };
        let file = data.join("tag.key");
        let key = match std::fs::read_to_string(&file) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let key = loopback::random_token()?;
                loopback::write_private(&file, key.as_bytes())?;
                key
            }
            key => key?,
        };
        Ok(Self {
            key,
            port,
            connected: AtomicBool::new(false),
            pairing: Mutex::default(),
            news: Mutex::default(),
            trying: Mutex::default(),
            log,
        })
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub async fn view(
        &self,
        library: &Mutex<Library>,
        profile: &Id,
    ) -> Result<TagsView, LibraryError> {
        Ok(TagsView {
            connected: self.is_connected(),
            titles: library.lock().await.tagged(profile).await?,
        })
    }

    /// What the last tap led to. Each one is told once.
    pub async fn take_news(&self) -> Option<TagNews> {
        let news = self.news.lock().await.take();
        news.filter(|(_, told)| told.elapsed() < FRESH)
            .map(|(news, _)| news)
    }

    /// The next tap pairs a tag instead of starting something.
    pub async fn start_pairing(
        &self,
        library: &Mutex<Library>,
        target: TagTarget,
    ) -> Result<(), TagError> {
        if !self.is_connected() {
            return Err(TagError::NotConnected);
        }
        library.lock().await.check_target(&target).await?;
        *self.pairing.lock().await = Some(Pairing {
            target,
            until: Instant::now() + PAIRING,
            tag: None,
        });
        Ok(())
    }

    /// The owner wants the tag that was just tapped, although it starts something else.
    pub async fn replace(&self, library: &Mutex<Library>, profile: &Id) -> Result<(), TagError> {
        let pairing = self.pairing.lock().await.take();
        let pairing = pairing.filter(|pairing| Instant::now() < pairing.until);
        let Some((tag, target)) = pairing.and_then(|pairing| Some((pairing.tag?, pairing.target)))
        else {
            return Err(TagError::TooLate);
        };
        let mut library = library.lock().await;
        Ok(library.pair_tag(profile, &tag, &target).await?)
    }

    /// Taps only tell what they are for a minute, or until this is called with `false`.
    pub async fn try_out(&self, on: bool) {
        *self.trying.lock().await = on.then(|| Instant::now() + TRYING);
    }

    async fn is_trying(&self) -> bool {
        let until = *self.trying.lock().await;
        until.is_some_and(|until| Instant::now() < until)
    }

    pub async fn stop_pairing(&self) {
        *self.pairing.lock().await = None;
    }

    /// Listens for taps, and connects again whenever Zaparoo comes back.
    pub async fn watch<L: Launcher + 'static>(
        self: &Arc<Self>,
        library: &Arc<Mutex<Library>>,
        broker: &Arc<Broker<L>>,
        home: &Arc<Home>,
    ) {
        loop {
            let (tap, mut taps) = tokio::sync::mpsc::unbounded_channel();
            tokio::select! {
                () = self.listen(|heard| {
                    let _ = tap.send(heard);
                }) => {}
                () = async {
                    while let Some(heard) = taps.recv().await {
                        let (tags, library) = (self.clone(), library.clone());
                        let (broker, home) = (broker.clone(), home.clone());
                        // Goes on when the connection ends.
                        tokio::spawn(async move {
                            let result = match heard {
                                Heard::Tap(token) => {
                                    tags.tapped(&token, &library, &broker, &home).await
                                }
                                Heard::Removed(reader) => tags.removed(reader, &library).await,
                            };
                            if let Err(error) = result {
                                tags.log.problem("a tag", error.as_ref());
                            }
                        });
                    }
                } => {}
            }
            if self.connected.swap(false, Ordering::Relaxed) {
                self.log.reader(false);
            }
            sleep(TRY_AGAIN).await;
        }
    }

    /// One connection, for as long as it lasts.
    async fn listen(&self, tell: impl Fn(Heard)) {
        let address = format!("ws://{}:{}/api/v0.1", Ipv4Addr::LOCALHOST, self.port);
        let Ok(Ok((mut socket, _))) = timeout(QUIET, connect_async(address)).await else {
            return;
        };
        let mut readers = Readers::new(Instant::now());
        self.connected.store(true, Ordering::Relaxed);
        self.log.reader(true);
        let mut asked = false;
        loop {
            let message = match timeout(QUIET, socket.next()).await {
                Ok(Some(Ok(message))) => message,
                Err(_) if !asked => {
                    asked = true;
                    if socket.send(Message::text("ping")).await.is_err() {
                        return;
                    }
                    continue;
                }
                _ => return,
            };
            asked = false;
            let Message::Text(text) = message else {
                continue;
            };
            // `pong` is no JSON.
            let Ok(news) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let token = serde_json::from_value::<Token>(news["params"].clone());
            match (news["method"].as_str(), token) {
                (Some("tokens.added"), Ok(token)) => {
                    let what = format!("{}/{}", token.uid, token.text);
                    if readers.is_tap(&token.reader_id, &what, Instant::now()) {
                        tell(Heard::Tap(token));
                    }
                }
                (Some("tokens.removed"), token) => {
                    let reader = token.ok().map(|token| token.reader_id);
                    let reader = reader.filter(|reader| !reader.is_empty());
                    readers.removed(reader.as_deref());
                    tell(Heard::Removed(reader));
                }
                // A reader that was just plugged in reports the tag that lies on it.
                (Some("readers.added"), _) => {
                    readers.settled = Some(Instant::now() + SETTLING);
                }
                _ => {}
            }
        }
    }

    async fn tapped<L: Launcher>(
        &self,
        token: &Token,
        library: &Mutex<Library>,
        broker: &Broker<L>,
        home: &Home,
    ) -> Result<(), crate::Failure> {
        let mut current = library.lock().await;
        let profile = current.first_profile().await?;
        let digest = self.digest(token)?;
        let known = match &digest {
            Some(digest) => current.tag_target(&profile, digest).await?,
            None => None,
        };
        self.log.tapped();
        if self.is_trying().await {
            drop(current);
            let kind = match (&digest, &known) {
                (None, _) => TagResult::Unusable,
                (_, None) => TagResult::Unknown,
                (_, Some(_)) => TagResult::Checked,
            };
            let mut news = told(kind, known);
            news.reader = Some(token.reader_id.clone());
            return Ok(self.tell(library, &profile, news).await?);
        }
        let mut pairing = self.pairing.lock().await;
        if pairing
            .as_ref()
            .is_some_and(|pairing| Instant::now() < pairing.until)
        {
            let news = match (digest, known) {
                (None, _) => told(TagResult::Unusable, None),
                (Some(digest), Some(known))
                    if pairing.as_ref().is_some_and(|new| new.target != known) =>
                {
                    if let Some(pairing) = pairing.as_mut() {
                        pairing.tag = Some(digest);
                    }
                    told(TagResult::Taken, Some(known))
                }
                (Some(digest), _) => {
                    let target = pairing.take().map(|pairing| pairing.target);
                    if let Some(target) = &target {
                        current.pair_tag(&profile, &digest, target).await?;
                    }
                    told(TagResult::Paired, target)
                }
            };
            drop(current);
            return Ok(self.tell(library, &profile, news).await?);
        }
        drop(pairing);
        drop(current);

        let Some(target) = known else {
            let result = match digest {
                Some(_) => TagResult::Unknown,
                None => TagResult::Unusable,
            };
            return Ok(self.tell(library, &profile, told(result, None)).await?);
        };
        let request = LaunchRequest {
            work_id: target.work_id.clone(),
            edition_id: None,
            source_id: target.source_id.clone(),
            return_to: None,
            instead_of: None,
        };
        let key = loopback::random_token()?;
        let begin = Instant::now();
        let answer = broker.launch(&profile, &key, Origin::Tag, &request).await?;
        let mut news = told(TagResult::Started, Some(target));
        match answer {
            Ok(receipt) => {
                self.log.launched(Origin::Tag, &receipt, begin.elapsed());
                if receipt.state == LaunchState::Failed {
                    news.kind = TagResult::Failed;
                }
                news.launch = Some(receipt);
            }
            Err(Refusal::Busy(playing)) => {
                news.kind = TagResult::Busy;
                news.launch = Some(*playing);
            }
            Err(Refusal::Choose(_)) => news.kind = TagResult::Choose,
            // A title that went away takes its tags with it.
            Err(Refusal::NoSuchWork | Refusal::KeyReused) => news = told(TagResult::Unknown, None),
        }
        let needs_somebody = matches!(
            news.kind,
            TagResult::Busy | TagResult::Choose | TagResult::Failed
        );
        self.tell(library, &profile, news).await?;
        if needs_somebody {
            home.bring_up(library).await?;
        }
        Ok(())
    }

    /// Only somebody who tries the reader out wants to know.
    async fn removed(
        &self,
        reader: Option<String>,
        library: &Mutex<Library>,
    ) -> Result<(), crate::Failure> {
        if !self.is_trying().await {
            return Ok(());
        }
        let profile = library.lock().await.first_profile().await?;
        let mut news = told(TagResult::Removed, None);
        news.reader = reader;
        Ok(self.tell(library, &profile, news).await?)
    }

    async fn tell(
        &self,
        library: &Mutex<Library>,
        profile: &Id,
        mut news: TagNews,
    ) -> Result<(), LibraryError> {
        let mut library = library.lock().await;
        if let Some(target) = &news.target {
            news.title = library.title_of(&target.work_id).await?;
        }
        *self.news.lock().await = Some((news, Instant::now()));
        library.tag_was_used(profile).await
    }

    /// `None` for a tag that can't be told apart for certain, or that Zaparoo acts on by itself: it runs
    /// what is written on a tag.
    fn digest(&self, token: &Token) -> std::io::Result<Option<String>> {
        let number: String = token
            .uid
            .chars()
            .filter(|letter| !matches!(letter, ':' | '-' | ' '))
            .collect();
        let is_number =
            number.len() >= 8 && number.chars().all(|letter| letter.is_ascii_hexdigit());
        if !is_number || !token.text.trim().is_empty() {
            return Ok(None);
        }
        let text = json!([self.key, number.to_ascii_lowercase()]).to_string();
        packaging::digest(text.as_bytes()).map(Some)
    }
}

fn told(kind: TagResult, target: Option<TagTarget>) -> TagNews {
    TagNews {
        kind,
        target,
        title: None,
        launch: None,
        reader: None,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;

    use broker::Started;
    use library::{Filter, Installed};
    use tokio::net::TcpListener;
    use tokio::sync::{broadcast, watch};
    use tokio::task::JoinHandle;

    use super::*;

    /// Counts what it would have started.
    #[derive(Clone, Default)]
    struct Counter(Arc<AtomicUsize>);

    impl Launcher for Counter {
        async fn start(&self, _: &Installed) -> Started {
            self.0.fetch_add(1, Ordering::SeqCst);
            Started::HandedOff
        }
    }

    /// Plays Zaparoo, for one connection after another.
    struct Zaparoo {
        say: broadcast::Sender<String>,
        connections: watch::Receiver<u32>,
        task: JoinHandle<()>,
    }

    async fn zaparoo() -> (Zaparoo, u16) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let say = broadcast::Sender::<String>::new(64);
        let (count, connections) = watch::channel(0);
        let messages = say.clone();
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let mut messages = messages.subscribe();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                count.send_modify(|count| *count += 1);
                while let Ok(text) = messages.recv().await {
                    if text == "hang up" || socket.send(Message::text(text)).await.is_err() {
                        break;
                    }
                }
            }
        });
        let zaparoo = Zaparoo {
            say,
            connections,
            task,
        };
        (zaparoo, port)
    }

    struct Room {
        folder: PathBuf,
        library: Arc<Mutex<Library>>,
        tags: Arc<Tags>,
        started: Counter,
        zaparoo: Zaparoo,
        watching: JoinHandle<()>,
        titles: Vec<Id>,
        profile: Id,
    }

    impl Room {
        /// With two films, Dawn and Harbor.
        async fn new(name: &str) -> Self {
            let folder = std::env::temp_dir();
            let folder = folder.join(format!("shelf-play-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let (zaparoo, port) = zaparoo().await;
            std::fs::write(
                folder.join("tags.json"),
                json!({ "port": port }).to_string(),
            )
            .unwrap();
            let mut library = Library::open(&folder).await.unwrap();
            let profile = library.first_profile().await.unwrap();
            sqlx::raw_sql(
                "INSERT INTO works (id, kind, title, sort_title) VALUES
                     ('dawn', 'movie', 'Dawn', 'dawn'), ('harbor', 'movie', 'Harbor', 'harbor');
                 INSERT INTO editions VALUES ('e1', 'dawn', ''), ('e2', 'harbor', '');
                 INSERT INTO sources (id, edition_id, work_id, provider, external_id) VALUES
                     ('s1', 'e1', 'dawn', 'file', '1'), ('s2', 'e2', 'harbor', 'file', '2');
                 INSERT INTO installations (id, source_id, root_ref, relative_path, available)
                     VALUES ('i1', 's1', 'films', '1', 1), ('i2', 's2', 'films', '2', 1);",
            )
            .execute(library.database())
            .await
            .unwrap();
            let page = library.browse(&Filter::default(), None, 10).await.unwrap();
            let titles = page.cards.into_iter().map(|card| card.id).collect();
            let library = Arc::new(Mutex::new(library));
            let started = Counter::default();
            let broker = Broker::new(library.clone(), started.clone()).await.unwrap();
            let log = Arc::new(Log::open(&folder));
            let home = Arc::new(Home::new(&folder, log.clone()));
            let broker = Arc::new(broker);
            let tags = Arc::new(Tags::open(&folder, log).unwrap());
            let watching = tokio::spawn({
                let (tags, library) = (tags.clone(), library.clone());
                async move { tags.watch(&library, &broker, &home).await }
            });
            let room = Self {
                folder,
                library,
                tags,
                started,
                zaparoo,
                watching,
                titles,
                profile,
            };
            room.connected(1).await;
            room
        }

        async fn connected(&self, times: u32) {
            let mut connections = self.zaparoo.connections.clone();
            connections.wait_for(|count| *count >= times).await.unwrap();
            while !self.tags.is_connected() {
                sleep(Duration::from_millis(5)).await;
            }
        }

        async fn settle(&self) {
            sleep(SETTLING + Duration::from_millis(50)).await;
        }

        fn say(&self, method: &str, uid: &str, text: &str) {
            let token = json!({"type": "ntag", "uid": uid, "text": text, "readerId": "r1",
                "scanTime": "2026-12-28T04:00:00Z"});
            let news = json!({"jsonrpc": "2.0", "method": method, "params": token});
            self.zaparoo.say.send(news.to_string()).unwrap();
        }

        fn put(&self, uid: &str) {
            self.say("tokens.added", uid, "");
        }

        fn take_away(&self, uid: &str) {
            self.say("tokens.removed", uid, "");
        }

        async fn news(&self) -> TagNews {
            loop {
                if let Some(news) = self.tags.take_news().await {
                    return news;
                }
                sleep(Duration::from_millis(1)).await;
            }
        }

        /// Long enough for anything that a tap would have done.
        async fn nothing_happens(&self) {
            sleep(Duration::from_millis(300)).await;
            assert_eq!(self.tags.take_news().await, None);
        }

        async fn pair(&self, uid: &str, title: usize) -> TagResult {
            let target = TagTarget {
                work_id: self.titles[title].clone(),
                source_id: None,
            };
            self.tags
                .start_pairing(&self.library, target)
                .await
                .unwrap();
            self.put(uid);
            let news = self.news().await;
            self.take_away(uid);
            news.kind
        }

        fn count(&self) -> usize {
            self.started.0.load(Ordering::SeqCst)
        }

        async fn over(&self, launch: &Id) {
            let mut library = self.library.lock().await;
            let ended = library.advance(launch, LaunchState::Ended, None).await;
            ended.unwrap();
        }

        async fn leave(self) {
            self.watching.abort();
            self.zaparoo.task.abort();
            let folder = self.folder.clone();
            drop(self);
            // Windows may still have the closed library open.
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    const DAWN: &str = "04:A1:B2:C3";
    const HARBOR: &str = "04a1b2c4";

    /// AC-1, EC-2, EC-4
    #[tokio::test(flavor = "multi_thread")]
    async fn a_tap_starts_its_film_once() {
        let room = Room::new("taps").await;
        room.put(DAWN);
        room.nothing_happens().await;
        room.settle().await;
        room.take_away(DAWN);
        assert_eq!(room.pair(DAWN, 0).await, TagResult::Paired);
        assert_eq!(room.pair(HARBOR, 1).await, TagResult::Paired);
        assert_eq!(room.count(), 0, "pairing starts nothing");

        // The same case again without taking it away, and once more after that.
        room.put(DAWN);
        room.put(DAWN);
        let news = room.news().await;
        assert_eq!(
            (news.kind, news.title.as_deref()),
            (TagResult::Started, Some("Dawn"))
        );
        room.nothing_happens().await;
        room.take_away(DAWN);
        room.put(DAWN);
        let again = room.news().await.launch;
        assert_eq!(again, news.launch, "it is being played already");
        assert_eq!(room.count(), 1);

        // Another case only asks.
        room.put(HARBOR);
        let other = room.news().await;
        assert_eq!(
            (other.kind, other.launch),
            (TagResult::Busy, news.launch.clone())
        );
        assert_eq!(room.count(), 1);
        room.over(&news.launch.unwrap().id).await;

        // The connection breaks while a case lies on the reader. Zaparoo reports it again.
        room.zaparoo.say.send("hang up".into()).unwrap();
        while room.tags.is_connected() {
            sleep(Duration::from_millis(5)).await;
        }
        room.connected(2).await;
        room.put(DAWN);
        room.nothing_happens().await;
        room.settle().await;
        room.take_away(DAWN);
        room.put(DAWN);
        assert_eq!(room.news().await.kind, TagResult::Started);
        assert_eq!(room.count(), 2);
        room.leave().await;
    }

    /// MC-34
    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_starts_while_somebody_tries_the_reader() {
        let room = Room::new("trial").await;
        room.settle().await;
        assert_eq!(room.pair(DAWN, 0).await, TagResult::Paired);
        // Pairing took the tag away, and that has to arrive first.
        room.nothing_happens().await;
        room.tags.try_out(true).await;
        room.put(DAWN);
        let news = room.news().await;
        assert_eq!(
            (news.kind, news.title.as_deref()),
            (TagResult::Checked, Some("Dawn"))
        );
        room.take_away(DAWN);
        assert_eq!(room.news().await.kind, TagResult::Removed);
        room.put(HARBOR);
        assert_eq!(room.news().await.kind, TagResult::Unknown);
        assert_eq!(room.count(), 0);
        room.take_away(HARBOR);
        assert_eq!(room.news().await.kind, TagResult::Removed);
        room.tags.try_out(false).await;
        room.put(DAWN);
        assert_eq!(room.news().await.kind, TagResult::Started);
        room.leave().await;
    }

    /// EC-1
    #[tokio::test(flavor = "multi_thread")]
    async fn only_a_tag_with_a_number_and_nothing_else_can_be_paired() {
        let room = Room::new("unusable").await;
        room.settle().await;
        for hidden in ["", "****", "0", "<redacted>"] {
            assert_eq!(room.pair(hidden, 0).await, TagResult::Unusable);
        }
        // Zaparoo would run this by itself.
        room.say("tokens.added", DAWN, "**launch:steam://21");
        assert_eq!(room.news().await.kind, TagResult::Unusable);
        room.tags.stop_pairing().await;
        room.take_away(DAWN);

        room.put(DAWN);
        assert_eq!(room.news().await.kind, TagResult::Unknown);
        room.take_away(DAWN);
        assert_eq!(room.pair(DAWN, 0).await, TagResult::Paired);
        assert_eq!(room.pair(DAWN, 0).await, TagResult::Paired);
        // It moves to another title only when the owner says so.
        assert_eq!(room.pair(DAWN, 1).await, TagResult::Taken);
        let titles = async || {
            let view = room.tags.view(&room.library, &room.profile).await.unwrap();
            let titles = view.titles.into_iter();
            titles
                .map(|one| (one.work_id, one.tags))
                .collect::<Vec<_>>()
        };
        assert_eq!(titles().await, [(room.titles[0].clone(), 1)]);
        let replaced = room.tags.replace(&room.library, &room.profile).await;
        replaced.unwrap();
        assert_eq!(titles().await, [(room.titles[1].clone(), 1)]);
        let late = room.tags.replace(&room.library, &room.profile).await;
        assert!(matches!(late, Err(TagError::TooLate)));

        let mut library = room.library.lock().await;
        let stored: String = sqlx::query_scalar("SELECT tag_digest FROM nfc_mappings")
            .fetch_one(library.database())
            .await
            .unwrap();
        assert!(!stored.contains("a1b2c3"), "the number stays unknown");
        library
            .forget_tags(&room.profile, &room.titles[1])
            .await
            .unwrap();
        drop(library);
        assert_eq!(titles().await, []);
        assert_eq!(room.count(), 0);
        room.leave().await;
    }

    /// NFR-6
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "measures time, so tools/check.sh runs it without other tests beside it"]
    async fn a_hundred_taps_start_a_hundred_films_quickly() {
        let room = Room::new("hundred").await;
        room.settle().await;
        room.pair(DAWN, 0).await;
        room.pair(HARBOR, 1).await;
        let mut times = Vec::new();
        for turn in 0..100 {
            let uid = [DAWN, HARBOR][turn % 2];
            let began = Instant::now();
            room.put(uid);
            let news = room.news().await;
            times.push(began.elapsed());
            assert_eq!(news.kind, TagResult::Started);
            assert_eq!(room.count(), turn + 1);
            room.over(&news.launch.unwrap().id).await;
            room.take_away(uid);
        }
        times.sort();
        println!("tag to handoff: p50 {:?}, p95 {:?}", times[49], times[94]);
        assert!(times[94] < Duration::from_millis(250));
        room.leave().await;
    }

    #[test]
    fn a_reader_that_never_reports_a_removal_waits_a_moment() {
        let start = Instant::now();
        let at = |millis| start + SETTLING + Duration::from_millis(millis);
        let mut readers = Readers::new(start);
        assert!(readers.is_tap("r", "a", at(0)));
        assert!(!readers.is_tap("r", "a", at(1000)));
        assert!(
            !readers.is_tap("r", "a", at(2400)),
            "it was there all along"
        );
        assert!(readers.is_tap("r", "a", at(4000)));
        assert!(readers.is_tap("r", "b", at(4100)));
        readers.removed(None);
        assert!(readers.is_tap("r", "b", at(4200)));
        assert!(!readers.is_tap("r", "b", at(9000)), "removals are told now");
    }
}
