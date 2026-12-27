//! Writes every file derived from `catalog/` and `fixtures/`.
//!
//! `cargo run -p contract-gen` updates them. Adding `-- --check` fails if any is out of date.

mod godot;
mod rust;
mod samples;
mod schema;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use contracts::Fixture;
use domain::Story;
use serde_json::Value;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> Result<ExitCode> {
    let check = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("usage: contract-gen [--check]".into()),
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut stale = false;
    for (path, content) in outputs(&root)? {
        let target = root.join(&path);
        if std::fs::read_to_string(&target).is_ok_and(|current| current == content) {
            continue;
        }
        if check {
            eprintln!("out of date: {}", path.display());
            stale = true;
        } else {
            std::fs::write(&target, content)?;
            println!("wrote {}", path.display());
        }
    }
    if stale {
        eprintln!("Run `cargo run -p contract-gen` and commit the result.");
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

fn outputs(root: &Path) -> Result<Vec<(PathBuf, String)>> {
    let catalog = read(root, "catalog/theme-catalog.json")?;
    let template = read(root, "catalog/mcp-tools.template.json")?;
    let history = read(root, "schemas/history.schema.json")?;
    let theme = schema::theme(&catalog);
    let tools = schema::expand_tools(&template, &catalog, &theme, &history)?;

    let mut files = vec![
        ("schemas/theme.schema.json".into(), pretty(&theme)?),
        ("schemas/mcp-tools.json".into(), pretty(&tools)?),
        (
            "schemas/capabilities.json".into(),
            pretty(&schema::capabilities(&catalog))?,
        ),
        (
            "crates/theme-model/src/generated.rs".into(),
            rust::types(&catalog),
        ),
        (
            "godot/addons/media_ui/generated/theme_catalog.gd".into(),
            godot::catalog(&catalog)?,
        ),
    ];
    let samples: Vec<String> = serde_json::from_value(catalog["enums"]["fixture"].clone())?;
    for name in samples {
        let base = if name == "empty" { "empty" } else { "mixed" };
        let (fixture, stories) = fixture(root, base)?;
        let projection = samples::projection(&name, fixture, stories)?;
        files.push((
            format!("fixtures/projections/{name}.json").into(),
            pretty(&serde_json::to_value(projection)?)?,
        ));
    }
    Ok(files)
}

fn fixture(root: &Path, name: &str) -> Result<(Fixture, Vec<Story>)> {
    let fixture: Fixture =
        serde_json::from_value(read(root, &format!("fixtures/{name}.fixture.json"))?)?;
    let stories = fixture
        .stories
        .iter()
        .map(|id| {
            Ok(serde_json::from_value(read(
                root,
                &format!("stories/{id}.json"),
            )?)?)
        })
        .collect::<Result<Vec<Story>>>()?;
    Ok((fixture, stories))
}

fn read(root: &Path, path: &str) -> Result<Value> {
    let text = std::fs::read_to_string(root.join(path)).map_err(|e| format!("{path}: {e}"))?;
    Ok(serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))?)
}

fn pretty(value: &Value) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)? + "\n")
}
