//! `media-core [--data <directory>]` runs the service. With `--home` at the end it brings up the TV app
//! too, through the service that runs already if there is one. Without a directory it uses the one
//! that a finished build has for each user.

// Otherwise Windows opens a console window with it at every sign-in.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use media_core::{
    Drives, Failure, Lock, Options, ThisComputer, ask_home, put_in_front, run, usual_data,
};

const TRIES: u32 = 100;
const PAUSE: Duration = Duration::from_millis(100);

#[tokio::main]
async fn main() -> ExitCode {
    let mut arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let home = arguments.last().is_some_and(|last| last == "--home");
    if home {
        arguments.pop();
    }
    let data = match arguments.as_slice() {
        [] => usual_data(),
        [name, data] if name == "--data" => Some(PathBuf::from(data)),
        _ => None,
    };
    let Some(data) = data else {
        eprintln!("Usage: media-core [--data <directory>] [--home]");
        return ExitCode::from(2);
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
    let drives = Drives::default();
    let options = Options {
        drives: drives.clone(),
        show_tv: home,
        home_button: true,
        lock: Lock::usual(),
        ..Options::default()
    };
    if !home {
        return run(data, ThisComputer::new(data, drives.clone()), options).await;
    }
    for _ in 0..TRIES {
        if ask_home(data).await?.is_some() {
            put_in_front().await;
            return Ok(Some(()));
        }
        if let Some(done) = run(
            data,
            ThisComputer::new(data, drives.clone()),
            options.clone(),
        )
        .await?
        {
            return Ok(Some(done));
        }
        tokio::time::sleep(PAUSE).await;
    }
    Err("the service that has this folder does not answer".into())
}
