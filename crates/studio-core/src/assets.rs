//! The images and media that a theme may name. A person approves a file by putting it in the
//! workspace's `assets` directory. No tool can add one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use domain::Id;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Problem;

const TYPES: [(&str, &str); 4] = [
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("webp", "image/webp"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub asset_id: String,
    pub media_type: String,
    pub bytes: u64,
}

pub fn list(directory: &Path) -> std::io::Result<Vec<Asset>> {
    let files = files(directory)?;
    Ok(files.into_iter().map(|(asset, _)| asset).collect())
}

/// Files whose name is a valid ID with a known extension, sorted by ID. Skips everything else,
/// links included.
pub fn files(directory: &Path) -> std::io::Result<Vec<(Asset, PathBuf)>> {
    let entries = match std::fs::read_dir(directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut assets = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let part =
            |part: Option<&std::ffi::OsStr>| part.and_then(|p| p.to_str()).map(str::to_owned);
        let (Some(name), Some(extension)) = (part(path.file_stem()), part(path.extension())) else {
            continue;
        };
        let known = TYPES.iter().find(|(known, _)| extension == *known);
        // `DirEntry::metadata` does not follow links.
        let metadata = entry.metadata()?;
        if let (Some((_, media_type)), Ok(id), true) =
            (known, Id::try_from(name), metadata.is_file())
        {
            let asset = Asset {
                asset_id: id.into(),
                media_type: (*media_type).into(),
                bytes: metadata.len(),
            };
            assets.push((asset, path));
        }
    }
    // Two files can share an ID. The path settles which one counts.
    assets.sort_by(|(a, x), (b, y)| (&a.asset_id, x).cmp(&(&b.asset_id, y)));
    assets.dedup_by(|(a, _), (b, _)| a.asset_id == b.asset_id);
    Ok(assets)
}

/// Every `assetId` in the document that is not on the list.
pub fn missing(document: &Value, assets: &[Asset]) -> Vec<Problem> {
    let known: BTreeSet<_> = assets.iter().map(|asset| asset.asset_id.as_str()).collect();
    let mut problems = Vec::new();
    find_ids(document, &mut |path, id| {
        if !known.contains(id) {
            problems.push(Problem::error(
                path,
                format!("UNKNOWN_ASSET: {id:?} is not an approved asset."),
                "Choose an ID from the assets topic, or ask the designer to add the file.",
            ));
        }
    });
    problems
}

/// Calls `found` with the path and value of every `assetId`.
pub fn find_ids(document: &Value, found: &mut impl FnMut(&str, &str)) {
    find_below(document, "", found);
}

fn find_below(value: &Value, path: &str, found: &mut impl FnMut(&str, &str)) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let path = format!("{path}/{key}");
                match value.as_str() {
                    Some(id) if key == "assetId" => found(&path, id),
                    _ => find_below(value, &path, found),
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                find_below(item, &format!("{path}/{index}"), found);
            }
        }
        _ => {}
    }
}
