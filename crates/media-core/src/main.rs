//! `media-core --data <directory>`

use std::path::PathBuf;
use std::process::ExitCode;

use media_core::{NotSetUp, run};

#[tokio::main]
async fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let data = match (arguments.next(), arguments.next(), arguments.next()) {
        (Some(name), Some(data), None) if name == "--data" => PathBuf::from(data),
        _ => {
            eprintln!("Usage: media-core --data <directory>");
            return ExitCode::from(2);
        }
    };
    let result = tokio::select! {
        result = run(&data, NotSetUp) => result,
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
