//! A small log for finding out what went wrong. It holds no titles, paths, tags or messages of other
//! programs: whatever is written here is fixed text from this program, a number or a random ID.

use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use contracts::{Diagnostics, LaunchReceipt, LaunchState};
use library::Origin;

/// Two files of this size, so that the newer one never starts empty.
const LARGEST: u64 = 256 * 1024;
const OLDEST: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Somebody notices an answer that takes longer.
const SLOW: Duration = Duration::from_millis(100);

pub struct Log {
    file: PathBuf,
    writing: Mutex<()>,
    since: SystemTime,
    answers: AtomicU64,
    slow: AtomicU64,
    waiting: AtomicU64,
    most_waiting: AtomicU64,
    started: AtomicU64,
    failed: AtomicU64,
    unclear: AtomicU64,
    taps: AtomicU64,
    reader_lost: AtomicU64,
    problems: AtomicU64,
}

impl Log {
    /// Starts counting from zero. What was logged a long time ago is deleted.
    pub fn open(data: &Path) -> Self {
        let log = Self {
            file: data.join("log/media-core.log"),
            writing: Mutex::default(),
            since: SystemTime::now(),
            answers: AtomicU64::default(),
            slow: AtomicU64::default(),
            waiting: AtomicU64::default(),
            most_waiting: AtomicU64::default(),
            started: AtomicU64::default(),
            failed: AtomicU64::default(),
            unclear: AtomicU64::default(),
            taps: AtomicU64::default(),
            reader_lost: AtomicU64::default(),
            problems: AtomicU64::default(),
        };
        for file in [&log.file, &log.older()] {
            let changed = fs::metadata(file).and_then(|data| data.modified());
            if changed.is_ok_and(|time| time.elapsed().is_ok_and(|age| age > OLDEST)) {
                let _ = fs::remove_file(file);
            }
        }
        log.write("service started");
        log
    }

    pub fn view(&self) -> Diagnostics {
        let since = self.since.duration_since(SystemTime::UNIX_EPOCH);
        Diagnostics {
            since: since.map_or(0, |since| since.as_secs()),
            answers: self.answers.load(Relaxed),
            slow_answers: self.slow.load(Relaxed),
            most_waiting: self.most_waiting.load(Relaxed),
            started: self.started.load(Relaxed),
            failed: self.failed.load(Relaxed),
            unclear: self.unclear.load(Relaxed),
            taps: self.taps.load(Relaxed),
            reader_lost: self.reader_lost.load(Relaxed),
            problems: self.problems.load(Relaxed),
        }
    }

    /// Something asked this service. Call the result once it has its answer.
    pub fn asked(&self) -> impl FnOnce(&str, u16) + '_ {
        let begin = std::time::Instant::now();
        let waiting = self.waiting.fetch_add(1, Relaxed) + 1;
        self.most_waiting.fetch_max(waiting, Relaxed);
        let done = Done(&self.waiting);
        // `route` is the pattern of the address, and never the address itself.
        move |route, status| {
            drop(done);
            let time = begin.elapsed();
            self.answers.fetch_add(1, Relaxed);
            if time > SLOW {
                self.slow.fetch_add(1, Relaxed);
            }
            if status >= 500 {
                self.problems.fetch_add(1, Relaxed);
            }
            if time > SLOW || status >= 500 {
                let time = time.as_millis();
                self.write(&format!("answer {status} after {time} ms to {route}"));
            }
        }
    }

    pub fn launched(&self, origin: Origin, receipt: &LaunchReceipt, time: Duration) {
        let count = match receipt.state {
            LaunchState::Failed => &self.failed,
            LaunchState::Unknown => &self.unclear,
            _ => &self.started,
        };
        count.fetch_add(1, Relaxed);
        let (id, time) = (receipt.id.as_str(), time.as_millis());
        self.write(&format!(
            "{id} from {origin:?} is {:?} after {time} ms",
            receipt.state
        ));
    }

    pub fn tapped(&self) {
        self.taps.fetch_add(1, Relaxed);
        self.write("tag tapped");
    }

    pub fn reader(&self, connected: bool) {
        if !connected {
            self.reader_lost.fetch_add(1, Relaxed);
        }
        let what = if connected { "answers" } else { "is gone" };
        self.write(&format!("the reader's program {what}"));
    }

    pub fn display(&self, connected: bool) {
        let what = if connected { "answers" } else { "is gone" };
        self.write(&format!("the front-panel display {what}"));
    }

    /// Goes to this program's own output in full. The log only gets the kind of error, because the text
    /// can hold a path or a title.
    pub fn problem(&self, part: &'static str, error: &(dyn Error + 'static)) {
        eprintln!("media-core: {part}: {error}");
        self.problems.fetch_add(1, Relaxed);
        self.write(&format!("problem with {part}: {}", kind(error)));
    }

    pub fn note(&self, what: &'static str) {
        self.write(what);
    }

    fn older(&self) -> PathBuf {
        self.file.with_extension("old.log")
    }

    fn write(&self, line: &str) {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        // The service goes on without a log, for example on a full disk.
        let _ = self.append(line);
    }

    fn append(&self, line: &str) -> std::io::Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        if fs::metadata(&self.file).is_ok_and(|data| data.len() >= LARGEST) {
            fs::rename(&self.file, self.older())?;
        }
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.file)?;
        let now = httpdate::fmt_http_date(SystemTime::now());
        file.write_all(format!("{now}  {line}\n").as_bytes())
    }
}

/// Also counts a request down whose client went away.
struct Done<'a>(&'a AtomicU64);

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

fn kind(error: &(dyn Error + 'static)) -> String {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(error) = error.downcast_ref::<std::io::Error>() {
            return format!("{:?}", error.kind());
        }
        next = error.source();
    }
    "no file error".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_small_and_keeps_names_out() {
        let folder = std::env::temp_dir().join(format!("shelf-play-log-{}", std::process::id()));
        let log = Log::open(&folder);
        let secret = std::io::Error::new(std::io::ErrorKind::NotFound, "D:/Films/Harbor.mkv");
        log.problem("pictures", &secret);
        let text = fs::read_to_string(&log.file).unwrap();
        assert!(text.contains("problem with pictures: NotFound"), "{text}");
        assert!(!text.contains("Harbor"), "{text}");

        for _ in 0..12_000 {
            log.note("a line that is about as long as most of them");
        }
        for file in [&log.file, &log.older()] {
            assert!(fs::metadata(file).unwrap().len() < LARGEST + 200);
        }

        let first = log.asked();
        let second = log.asked();
        first("/v1/library", 200);
        drop(second);
        let view = log.view();
        assert_eq!((view.answers, view.most_waiting, view.problems), (1, 2, 1));
        log.asked()("/v1/library", 200);
        assert_eq!(log.view().most_waiting, 2, "nothing waits any more");
        let _ = fs::remove_dir_all(folder);
    }
}
