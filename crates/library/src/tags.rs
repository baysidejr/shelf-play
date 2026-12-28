//! Tags that start a title. Only a digest of the tag's number is kept, made with a key of this computer.

use contracts::{TagTarget, TaggedTitle};
use domain::Id;
use sqlx::Row;

use crate::{Library, LibraryError, Result, announce, stored_id};

impl Library {
    pub async fn tag_target(&mut self, profile: &Id, digest: &str) -> Result<Option<TagTarget>> {
        let row = sqlx::query(
            "SELECT work_id, source_id FROM nfc_mappings WHERE profile_id = ? AND tag_digest = ?",
        )
        .bind(profile.as_str())
        .bind(digest)
        .fetch_optional(&mut self.db)
        .await?;
        row.map(|row| {
            let source: Option<String> = row.try_get(1)?;
            Ok(TagTarget {
                work_id: stored_id(row.try_get(0)?)?,
                source_id: source.map(stored_id).transpose()?,
            })
        })
        .transpose()
    }

    /// Whatever the tag started before, it starts this now.
    pub async fn pair_tag(&mut self, profile: &Id, digest: &str, target: &TagTarget) -> Result<()> {
        self.check_target(target).await?;
        let source = target.source_id.as_ref().map(Id::as_str);
        sqlx::query(
            "INSERT INTO nfc_mappings (profile_id, tag_digest, work_id, source_id)
             VALUES (?, ?, ?, ?) ON CONFLICT (profile_id, tag_digest)
             DO UPDATE SET work_id = excluded.work_id, source_id = excluded.source_id",
        )
        .bind(profile.as_str())
        .bind(digest)
        .bind(target.work_id.as_str())
        .bind(source)
        .execute(&mut self.db)
        .await?;
        Ok(())
    }

    /// Makes sure that the title, and the copy if one is named, are in the library.
    pub async fn check_target(&mut self, target: &TagTarget) -> Result<()> {
        let source = target.source_id.as_ref().map(Id::as_str);
        let known = sqlx::query(
            "SELECT 1 FROM works WHERE id = ?1 AND (?2 IS NULL OR EXISTS
                 (SELECT 1 FROM sources WHERE id = ?2 AND work_id = ?1))",
        )
        .bind(target.work_id.as_str())
        .bind(source)
        .fetch_optional(&mut self.db)
        .await?;
        known.map(|_| ()).ok_or(LibraryError::NotFound)
    }

    /// The tags of a title start nothing any more.
    pub async fn forget_tags(&mut self, profile: &Id, work: &Id) -> Result<()> {
        sqlx::query("DELETE FROM nfc_mappings WHERE profile_id = ? AND work_id = ?")
            .bind(profile.as_str())
            .bind(work.as_str())
            .execute(&mut self.db)
            .await?;
        Ok(())
    }

    pub async fn tagged(&mut self, profile: &Id) -> Result<Vec<TaggedTitle>> {
        let rows = sqlx::query(
            "SELECT work_id, count(*) FROM nfc_mappings WHERE profile_id = ?
             GROUP BY work_id ORDER BY work_id",
        )
        .bind(profile.as_str())
        .fetch_all(&mut self.db)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(TaggedTitle {
                    work_id: stored_id(row.try_get(0)?)?,
                    tags: row.try_get(1)?,
                })
            })
            .collect()
    }

    pub async fn title_of(&mut self, work: &Id) -> Result<Option<String>> {
        let title = sqlx::query_scalar("SELECT title FROM works WHERE id = ?");
        Ok(title
            .bind(work.as_str())
            .fetch_optional(&mut self.db)
            .await?)
    }

    /// Something for the TV app to say about a tap.
    pub async fn tag_was_used(&mut self, profile: &Id) -> Result<()> {
        let note = serde_json::json!({});
        announce(&mut self.db, "tag.used", Some(profile.as_str()), &note).await
    }
}
