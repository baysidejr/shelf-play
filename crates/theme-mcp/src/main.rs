//! `theme-mcp --workspace <directory> [--grant read|edit|export]`
//!
//! Each grant includes the ones before it. `export` is the default.
//!
//! A local MCP client starts this program and talks to it over stdin and stdout. It passes tool
//! calls to the authoring service that Theme Studio also uses.

mod bridge;
mod reference;

use std::path::PathBuf;
use std::process::ExitCode;

use rmcp::ServiceExt;
use rmcp::transport::stdio;
use studio_core::Grant;

use crate::bridge::Bridge;

#[tokio::main]
async fn main() -> ExitCode {
    let Some((workspace, grants)) = options() else {
        eprintln!("Usage: theme-mcp --workspace <directory> [--grant read|edit|export]");
        return ExitCode::from(2);
    };
    if !workspace.is_dir() {
        eprintln!("theme-mcp: {} is not a directory", workspace.display());
        return ExitCode::from(2);
    }
    let result = async {
        let bridge = Bridge::new(workspace, grants)?;
        bridge.serve(stdio()).await?.waiting().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    match result.await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("theme-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}

fn options() -> Option<(PathBuf, Vec<Grant>)> {
    let mut workspace = None;
    let mut grants = vec![Grant::Read, Grant::Edit, Grant::Export];
    let mut arguments = std::env::args_os().skip(1);
    while let Some(name) = arguments.next() {
        let value = arguments.next()?;
        match (name.to_str()?, value.to_str()) {
            ("--workspace", _) => workspace = Some(value.into()),
            ("--grant", Some("read")) => grants = vec![Grant::Read],
            ("--grant", Some("edit")) => grants = vec![Grant::Read, Grant::Edit],
            ("--grant", Some("export")) => {}
            _ => return None,
        }
    }
    Some((workspace?, grants))
}
