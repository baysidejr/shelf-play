//! `media-core --data <directory>` runs the service. With `--home` at the end it brings up the TV app
//! too, through the service that runs already if there is one. A remote's Home button runs that.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use media_core::{Failure, NotSetUp, ask_home, run};

const TRIES: u32 = 100;
const PAUSE: Duration = Duration::from_millis(100);

#[tokio::main]
async fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let given = [(); 4].map(|()| arguments.next());
    let (data, home) = match given {
        [Some(name), Some(data), None, _] if name == "--data" => (PathBuf::from(data), false),
        [Some(name), Some(data), Some(home), None] if name == "--data" && home == "--home" => {
            (PathBuf::from(data), true)
        }
        _ => {
            eprintln!("Usage: media-core --data <directory> [--home]");
            return ExitCode::from(2);
        }
    };
    let result = tokio::select! {
        result = serve(&data, home) => result,
        result = tokio::signal::ctrl_c() => result.map(Some).map_err(Into::into),
    };
    match result {
        Ok(Some(())) => ExitCode::SUCCESS,
        Ok(None) => {
            eprintln!("media-core: already running");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("media-core: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Two Home presses can both find no service. One of them becomes it, and the other then asks it.
async fn serve(data: &Path, home: bool) -> Result<Option<()>, Failure> {
    if !home {
        return run(data, NotSetUp, false).await;
    }
    for _ in 0..TRIES {
        if ask_home(data).await?.is_some() {
            return Ok(Some(()));
        }
        if let Some(done) = run(data, NotSetUp, true).await? {
            return Ok(Some(done));
        }
        tokio::time::sleep(PAUSE).await;
    }
    Err("the service that has this folder does not answer".into())
}
