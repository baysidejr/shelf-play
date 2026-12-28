//! `media-center-measure` lies in the folder of a finished build. It measures that build with 100,000
//! made-up titles in a temporary folder, and compares the results with the targets in the design
//! document. It never opens the real library.

use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use loopback::Endpoint;
use media_core::{ask_to_quit, endpoint_file, is_running};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use tokio::time::sleep;

mod fill;
mod processes;
mod report;

use processes::Usage;
use report::{Report, percentile};

const USAGE: &str = "Usage: media-center-measure [--quick] [--compatibility] [--report <file>]

Takes about 25 minutes. Close games and other programs first, and leave the computer alone meanwhile.
  --quick            Takes about 5 minutes and shows only whether something is badly wrong
  --compatibility    Draws with OpenGL, to compare it with the usual way
  --report <file>    Where to write the results, instead of measurements.md in this folder";

type Failure = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Failure>;

const QUERIES: usize = 1_000;
const LONGEST: Duration = Duration::from_secs(120);
const SOON: Duration = Duration::from_millis(2);

/// How much of each protocol in the design document to run.
struct Plan {
    starts: usize,
    minutes: f64,
    /// Before the idle use is measured.
    rest: Duration,
    idle: Duration,
}

const FULL: Plan = Plan {
    starts: 30,
    minutes: 10.0,
    rest: Duration::from_secs(5 * 60),
    idle: Duration::from_secs(60),
};
const QUICK: Plan = Plan {
    starts: 5,
    minutes: 0.5,
    rest: Duration::from_secs(20),
    idle: Duration::from_secs(15),
};

/// What the TV app writes. Times are in milliseconds, except the two moments.
#[derive(Deserialize)]
struct Seen {
    ready: f64,
    #[serde(default)]
    complete: f64,
    #[serde(default)]
    titles: usize,
    #[serde(default)]
    screen: Value,
    /// In MiB.
    #[serde(default, rename = "graphicsMemory")]
    graphics_memory: f64,
    #[serde(default)]
    frames: Vec<f64>,
    #[serde(default)]
    presses: Vec<f64>,
    #[serde(default)]
    switches: Vec<f64>,
}

struct Room {
    programs: PathBuf,
    folder: PathBuf,
    /// Draws with OpenGL.
    compatibility: bool,
    data: PathBuf,
}

impl Drop for Room {
    fn drop(&mut self) {
        // A virus scanner can hold on to a file for a moment. The system clears this folder later.
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let mut plan = FULL;
    let mut compatibility = false;
    let mut file = PathBuf::from("measurements.md");
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        match (argument.to_str(), arguments.len()) {
            (Some("--quick"), _) => plan = QUICK,
            (Some("--compatibility"), _) => compatibility = true,
            (Some("--report"), 1..) => file = arguments.next().unwrap_or_default().into(),
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let result = tokio::select! {
        result = measure(&plan, compatibility) => result,
        _ = tokio::signal::ctrl_c() => Err("stopped".into()),
    };
    let written = result.and_then(|report| {
        let text = report.to_string();
        println!("\n{text}");
        std::fs::write(&file, text)?;
        Ok(report.is_good())
    });
    match written {
        Ok(good) => {
            println!("Written to {}", file.display());
            if good {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("media-center-measure: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn measure(plan: &Plan, compatibility: bool) -> Result<Report> {
    let programs = std::env::current_exe()?;
    let programs = programs.parent().ok_or("this program has no folder")?;
    let folder = std::env::temp_dir().join(format!("media-center-measure-{}", std::process::id()));
    let room = Room {
        programs: programs.into(),
        compatibility,
        data: folder.join("library"),
        folder,
    };
    let result = run(&room, plan).await;
    // Neither may outlive this program, whatever went wrong.
    if is_running(&room.data).unwrap_or(false) {
        room.close().await?;
    }
    result
}

async fn run(room: &Room, plan: &Plan) -> Result<Report> {
    let mut report = Report::new()?;
    let begin = Instant::now();
    let say = |what: &str| println!("{:>5.0} s  {what}", begin.elapsed().as_secs_f64());

    say("Making 80,000 games and 20,000 films");
    fill::fill(&room.programs, &room.folder, &room.data).await?;

    say("Reading the library while the films are being added");
    let service = room.start_service()?;
    let client = Session::join(&room.data).await?;
    let (queries, import) = client.read_during_scan().await?;
    report.limit(
        "A page of 50 titles while films are added, p95",
        percentile(&queries, 95),
        20.0,
        "ms",
    );
    report.note("Adding 20,000 films", import.as_secs_f64(), "s");
    room.end(service).await?;

    say("Starting the service");
    let mut times = Vec::new();
    for _ in 0..plan.starts {
        let start = Instant::now();
        let service = room.start_service()?;
        Session::join(&room.data).await?.page().await?;
        times.push(milliseconds(start.elapsed()));
        room.end(service).await?;
    }
    report.limit("Service ready, p95", percentile(&times, 95), 500.0, "ms");

    say("Starting the TV app");
    let mut times = Vec::new();
    for number in 0..plan.starts {
        let (mut app, start, file) = room.start_tv(&format!("start-{number}"), 0.0)?;
        let seen = wait_for(&file, LONGEST).await?;
        times.push((seen.ready - start) * 1000.0);
        app.wait().await?;
        room.close().await?;
    }
    report.limit(
        "First screen takes input, p95",
        percentile(&times, 95),
        2_000.0,
        "ms",
    );

    say("Walking through the screens");
    let (app, start, file) = room.start_tv("walk", plan.minutes)?;
    let walk = Duration::from_secs_f64(plan.minutes * 60.0);
    let seen = wait_for(&file, walk * 2 + LONGEST).await?;
    if seen.titles < fill::TITLES {
        return Err(format!("the TV app shows only {} titles", seen.titles).into());
    }
    report.note(
        "All titles are there after",
        (seen.complete - start) * 1000.0,
        "ms",
    );
    report.screen(&seen.screen);
    report.frames(&seen.frames, &seen.screen);
    report.limit(
        "Press to drawn frame, p95",
        percentile(&seen.presses, 95),
        50.0,
        "ms",
    );
    report.limit(
        "Another theme, p95",
        percentile(&seen.switches, 95),
        1_000.0,
        "ms",
    );

    report.note(
        "Graphics memory after the walk",
        seen.graphics_memory,
        "MiB",
    );

    say("Leaving the Home screen alone");
    sleep(plan.rest).await;
    let usage = Usage::measure(&room.programs, plan.idle).await?;
    report.idle("Home screen", &usage);
    std::fs::write(file.with_extension("json.minimize"), "")?;
    sleep(plan.rest.min(Duration::from_secs(30))).await;
    let usage = Usage::measure(&room.programs, plan.idle).await?;
    report.idle("in the background", &usage);
    room.end(app).await?;
    say("Done");
    Ok(report)
}

impl Room {
    fn program(&self, name: &str) -> Command {
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let mut command = Command::new(self.programs.join(file));
        command.stdin(Stdio::null()).stdout(Stdio::null());
        command.stderr(Stdio::null()).kill_on_drop(true);
        command
    }

    fn start_service(&self) -> Result<Child> {
        // Only a file from this start says that it is ready.
        let _ = std::fs::remove_file(endpoint_file(&self.data));
        let mut service = self.program("media-core");
        Ok(service.arg("--data").arg(&self.data).spawn()?)
    }

    /// Also returns when that was, and the file that it will write.
    fn start_tv(&self, name: &str, minutes: f64) -> Result<(Child, f64, PathBuf)> {
        let _ = std::fs::remove_file(endpoint_file(&self.data));
        let file = self.folder.join(format!("{name}.json"));
        let start = SystemTime::now().duration_since(UNIX_EPOCH)?;
        let mut app = self.program("media-center");
        if self.compatibility {
            app.args(["--rendering-method", "gl_compatibility"]);
        }
        let app = app
            .arg("--")
            .arg(format!("--data={}", self.data.display()))
            .arg(format!("--measure={}", file.display()))
            .arg(format!("--minutes={minutes}"))
            .spawn()?;
        Ok((app, start.as_secs_f64(), file))
    }

    /// Closes the service, and the TV app with it.
    async fn close(&self) -> Result<()> {
        ask_to_quit(&self.data).await?;
        let start = Instant::now();
        while is_running(&self.data)? {
            if start.elapsed() > LONGEST {
                return Err("the service does not close".into());
            }
            sleep(SOON).await;
        }
        Ok(())
    }

    async fn end(&self, mut program: Child) -> Result<()> {
        self.close().await?;
        tokio::time::timeout(LONGEST, program.wait()).await??;
        Ok(())
    }
}

async fn wait_for(file: &Path, longest: Duration) -> Result<Seen> {
    let start = Instant::now();
    while !file.exists() {
        if start.elapsed() > longest {
            return Err("the TV app does not answer".into());
        }
        sleep(Duration::from_millis(50)).await;
    }
    Ok(serde_json::from_slice(&std::fs::read(file)?)?)
}

/// Reads the library as the TV app does.
struct Session {
    http: Client,
    base: String,
    token: String,
}

impl Session {
    async fn join(data: &Path) -> Result<Self> {
        #[derive(Deserialize)]
        struct Joined {
            token: String,
        }
        let start = Instant::now();
        let endpoint = loop {
            match Endpoint::read(&endpoint_file(data)) {
                Ok(endpoint) => break endpoint,
                Err(error) if start.elapsed() > LONGEST => return Err(error.into()),
                Err(_) => sleep(SOON).await,
            }
        };
        let http = Client::builder().no_proxy().build()?;
        let base = format!("http://{}/v1", endpoint.address);
        let hello = json!({"secret": endpoint.secret, "version": 1});
        let reply = http.post(format!("{base}/session")).json(&hello);
        let reply = reply.send().await?.error_for_status()?;
        let joined: Joined = reply.json().await?;
        Ok(Self {
            http,
            base,
            token: joined.token,
        })
    }

    async fn read(&self, path: &str) -> Result<Value> {
        let request = self.http.get(format!("{}{path}", self.base));
        let reply = request.bearer_auth(&self.token).send().await?;
        Ok(reply.error_for_status()?.json().await?)
    }

    async fn page(&self) -> Result<Value> {
        self.read("/library?limit=50").await
    }

    /// The times of the reads, and how long the scan took. The reads are spread over all of it, and go
    /// on until there are enough of them.
    async fn read_during_scan(&self) -> Result<(Vec<f64>, Duration)> {
        let shelves = [
            "/library?limit=50",
            "/library?limit=50&kind=game&available=true",
            "/library?limit=50&kind=game&provider=steam",
            "/library?limit=50&kind=movie",
        ];
        let start = Instant::now();
        let last = format!("/library?limit=1&query={}", fill::LAST);
        let mut times = Vec::new();
        let mut scan = None;
        while scan.is_none() || times.len() < QUERIES {
            let begin = Instant::now();
            self.read(shelves[times.len() % shelves.len()]).await?;
            times.push(milliseconds(begin.elapsed()));
            // The last film by name. All films are recorded in this order.
            if scan.is_none() && times.len() % 50 == 0 {
                let last = self.read(&last);
                if last.await?["cards"]
                    .as_array()
                    .is_some_and(|cards| !cards.is_empty())
                {
                    scan = Some(start.elapsed());
                }
            }
            if start.elapsed() > LONGEST * 5 {
                return Err("the films do not show up".into());
            }
            sleep(SOON).await;
        }
        Ok((times, scan.unwrap_or_default()))
    }
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
