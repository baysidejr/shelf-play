//! `studio-core --workspace <directory> [--idle-seconds <n>]`

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use studio_core::Workspace;
use studio_core::server::serve;

const IDLE_SECONDS: u64 = 10 * 60;

#[tokio::main]
async fn main() -> ExitCode {
    let Some((directory, idle)) = options() else {
        eprintln!("Usage: studio-core --workspace <directory> [--idle-seconds <n>]");
        return ExitCode::from(2);
    };
    let result = async {
        let workspace = Workspace::open(&directory).await?;
        tokio::select! {
            result = serve(workspace, &directory, idle) => result?,
            result = tokio::signal::ctrl_c() => result?,
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    match result.await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("studio-core: {error}");
            ExitCode::FAILURE
        }
    }
}

fn options() -> Option<(PathBuf, Duration)> {
    let mut directory = None;
    let mut idle = IDLE_SECONDS;
    let mut arguments = std::env::args_os().skip(1);
    while let Some(name) = arguments.next() {
        let value = arguments.next()?;
        match name.to_str()? {
            "--workspace" => directory = Some(value.into()),
            "--idle-seconds" => idle = value.to_str()?.parse().ok()?,
            _ => return None,
        }
    }
    Some((directory?, Duration::from_secs(idle)))
}
