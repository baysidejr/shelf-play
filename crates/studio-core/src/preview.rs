//! Pictures and input traces, made by a separate Godot process.
//!
//! The worker gets a document and the name of a sample library. It never learns how to reach this
//! service or a real library.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::StudioError;

const TIME_LIMIT: Duration = Duration::from_secs(10);
/// Where `tools/install-godot.sh` puts the pinned version.
const GODOT: &str = if cfg!(windows) {
    ".tools/godot-4.8-stable/Godot_v4.8-stable_win64.exe"
} else if cfg!(target_os = "macos") {
    ".tools/godot-4.8-stable/Godot.app/Contents/MacOS/Godot"
} else {
    ".tools/godot-4.8-stable/Godot_v4.8-stable_linux.x86_64"
};

pub struct Previewer {
    directory: PathBuf,
    /// One worker at a time.
    busy: Mutex<()>,
}

impl Previewer {
    /// Exchanges files with the worker in `directory`.
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            busy: Mutex::default(),
        }
    }

    /// Runs the worker, and returns its result and its picture if there is one. Dropping the
    /// future stops the worker.
    pub async fn run(&self, job: &Value, picture: bool) -> Result<(Value, Vec<u8>), StudioError> {
        let _busy = self.busy.lock().await;
        self.work(job, picture).await.map_err(|reason| {
            eprintln!("studio-core: preview failed: {reason}");
            let message = if picture {
                "No picture could be drawn. Don't describe how the screen looks. studio_simulate may still work."
            } else {
                "The theme could not be run. Run tools/studio.sh once to set Godot up."
            };
            StudioError::new("PREVIEW_UNAVAILABLE", message)
        })
    }

    async fn work(
        &self,
        job: &Value,
        picture: bool,
    ) -> Result<(Value, Vec<u8>), Box<dyn std::error::Error + Send + Sync>> {
        let (mut command, worker) = match packaged() {
            Some(command) => (command, &["--", "--preview"][..]),
            None => (
                godot().ok_or("the Godot project was not found beside this program")?,
                &["--script", "res://preview/worker.gd", "--"][..],
            ),
        };
        // Starting empty means that an old result is never taken for a new one.
        match tokio::fs::remove_dir_all(&self.directory).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        tokio::fs::create_dir_all(&self.directory).await?;
        let [input, output, frame] =
            ["job.json", "result.json", "frame.png"].map(|name| self.directory.join(name));
        tokio::fs::write(&input, job.to_string()).await?;

        if picture {
            // Drawing needs a window. Keep it small and out of sight.
            command.args(["--resolution", "64x64", "--position", "-4000,-4000"]);
        } else {
            command.arg("--headless");
        }
        command.args(worker).args([&input, &output]);
        if picture {
            command.arg(&frame);
        }
        let mut process = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let status = tokio::time::timeout(TIME_LIMIT, process.wait()).await??;
        if !status.success() {
            return Err(format!("the worker stopped with {status}").into());
        }
        let result = serde_json::from_slice(&tokio::fs::read(output).await?)?;
        let frame = if picture {
            tokio::fs::read(frame).await?
        } else {
            Vec::new()
        };
        Ok((result, frame))
    }
}

/// The TV app of a finished build, which lies next to this program and brings its own Godot.
fn packaged() -> Option<Command> {
    let app = format!("media-center{}", std::env::consts::EXE_SUFFIX);
    let app = std::env::current_exe().ok()?.with_file_name(app);
    let mut command = Command::new(&app);
    command.args(["--audio-driver", "Dummy"]);
    app.is_file().then_some(command)
}

/// Runs the pinned Godot, or the one in `STUDIO_GODOT`, on the project in this checkout.
pub fn godot() -> Option<Command> {
    let root = checkout()?;
    let program = std::env::var_os("STUDIO_GODOT").map_or_else(|| root.join(GODOT), PathBuf::from);
    let mut command = Command::new(program);
    command
        .args(["--audio-driver", "Dummy", "--path"])
        .arg(root.join("godot"));
    Some(command)
}

/// The source checkout that this program was built in.
fn checkout() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    let found = program
        .ancestors()
        .find(|directory| directory.join("godot/preview/worker.gd").is_file());
    found.map(Path::to_owned)
}
