//! Covers and wide pictures of titles. The library keeps copies, so they stay when a drive goes away.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use domain::{Pictures, Provider};
use sqlx::Connection;
use sqlx::sqlite::SqliteConnection;

use crate::scan::bump;
use crate::{Asset, Library, Result, keep_asset, remove};

/// Larger files are no covers.
const LARGEST: u64 = 16 * 1024 * 1024;

/// The pictures that were found for one copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub provider: Provider,
    pub external_id: String,
    pub pictures: Pictures,
}

impl Library {
    /// Copies pictures for copies that a scan recorded. A picture that is missing, damaged or too large is
    /// left out, and the title keeps what it has.
    pub async fn show_pictures(&mut self, found: &[Shown]) -> Result<()> {
        let mut kept = Vec::new();
        for one in found {
            for (role, file) in [
                ("cover", &one.pictures.cover),
                ("backdrop", &one.pictures.backdrop),
            ] {
                if let Some(file) = file
                    && let Some(asset) = self.copy(file)?
                {
                    kept.push((one, role, asset));
                }
            }
        }
        if kept.is_empty() {
            return Ok(());
        }
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let mut changed = false;
        for (one, role, asset) in kept {
            changed |= show(&mut tx, one, role, &asset).await?;
        }
        if changed {
            bump(&mut tx).await?;
        }
        Ok(tx.commit().await?)
    }

    pub(crate) fn copy(&self, file: &Path) -> Result<Option<Asset>> {
        let staging = self.root.join("staging-pictures");
        remove(&staging)?;
        fs::create_dir_all(&staging)?;
        let extension = file.extension().unwrap_or_default().to_string_lossy();
        let copy = staging.join(format!("picture.{}", extension.to_lowercase()));
        let asset = if copy_file(file, &copy).is_ok() && packaging::is_picture(&copy) {
            Some(self.keep(&copy)?)
        } else {
            None
        };
        remove(&staging)?;
        Ok(asset)
    }
}

fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut from = File::open(from)?.take(LARGEST + 1);
    if std::io::copy(&mut from, &mut File::create(to)?)? > LARGEST {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    Ok(())
}

/// Says whether the title looks different now.
async fn show(db: &mut SqliteConnection, one: &Shown, role: &str, asset: &Asset) -> Result<bool> {
    let work: Option<String> =
        sqlx::query_scalar("SELECT work_id FROM sources WHERE provider = ? AND external_id = ?")
            .bind(one.provider.as_str())
            .bind(&one.external_id)
            .fetch_optional(&mut *db)
            .await?;
    let Some(work) = work else {
        return Ok(false);
    };
    keep_asset(db, asset).await?;
    // The copies of one title would take turns, so the first picture stays then.
    sqlx::query(
        "DELETE FROM work_assets WHERE work_id = ?1 AND role = ?2 AND asset_id <> ?3
         AND (SELECT count(*) FROM sources WHERE work_id = ?1) = 1",
    )
    .bind(&work)
    .bind(role)
    .bind(asset.id.as_str())
    .execute(&mut *db)
    .await?;
    let added = sqlx::query(
        "INSERT INTO work_assets (work_id, role, asset_id) SELECT ?1, ?2, ?3
         WHERE NOT EXISTS (SELECT 1 FROM work_assets WHERE work_id = ?1 AND role = ?2)",
    )
    .bind(&work)
    .bind(role)
    .bind(asset.id.as_str())
    .execute(db)
    .await?;
    Ok(added.rows_affected() > 0)
}
