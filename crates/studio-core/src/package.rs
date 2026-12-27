//! Puts a revision and its pictures into one file in the workspace's `packages` directory.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use packaging::PackageError;
use serde_json::Value;

use crate::document::Kind;
use crate::{Problem, StudioError, assets};

pub struct Package {
    pub kind: Kind,
    pub id: String,
    pub version: u32,
    pub document: Value,
    /// Where approved pictures are.
    pub assets: PathBuf,
    /// Where the finished package goes.
    pub packages: PathBuf,
}

impl Package {
    /// Returns the SHA-256 of the finished file.
    pub fn write(&self) -> Result<String, StudioError> {
        self.try_write().map_err(|error| match error {
            PackageError::Refused { file, reason } => StudioError {
                issues: vec![Problem::error(
                    "",
                    format!("{file}: {reason}"),
                    "Ask the designer to replace the file, or use another one.",
                )],
                ..StudioError::new("PACKAGE_INVALID", "This revision can't be exported yet.")
            },
            error => {
                eprintln!("studio-core: export failed: {error}");
                StudioError {
                    retryable: true,
                    ..StudioError::new("STORAGE_FAILED", "The package could not be saved.")
                }
            }
        })
    }

    fn try_write(&self) -> Result<String, PackageError> {
        let kind = match self.kind {
            Kind::Theme => packaging::Kind::Theme,
            Kind::History => packaging::Kind::History,
        };
        std::fs::create_dir_all(&self.packages)?;
        let draft = self.packages.join("export.tmp");
        // It replaces what an interrupted export left behind.
        let mut file = File::options()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&draft)?;
        packaging::write(
            kind,
            &self.id,
            self.version,
            &self.document,
            &self.pictures()?,
            &mut file,
        )?;
        file.sync_all()?;
        drop(file);
        let digest = packaging::digest(BufReader::new(File::open(&draft)?))?;
        let name = format!("{}-{}.{}", self.id, self.version, kind.extension());
        std::fs::rename(draft, self.packages.join(name))?;
        Ok(digest)
    }

    /// Only the ones that the document names.
    fn pictures(&self) -> std::io::Result<Vec<packaging::Asset>> {
        let mut named = BTreeSet::new();
        assets::find_ids(&self.document, &mut |_, id| {
            named.insert(id.to_owned());
        });
        let approved = assets::files(&self.assets)?;
        Ok(approved
            .into_iter()
            .filter(|(asset, _)| named.contains(&asset.asset_id))
            .map(|(asset, path)| {
                let extension = path.extension().unwrap_or_default().to_string_lossy();
                packaging::Asset {
                    name: format!("{}.{}", asset.asset_id, extension.to_ascii_lowercase()),
                    path,
                }
            })
            .collect())
    }
}
