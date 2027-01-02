//! Reading the shelves, one page at a time.

use contracts::{EditionSummary, SourceSummary, WorkCard, WorkDetail};
use domain::{Id, Provider, WorkKind, sort_title};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnection, SqliteRow};
use sqlx::{Connection, QueryBuilder, Row, Sqlite};

use crate::facts::about;
use crate::scan::bump;
use crate::{Library, LibraryError, Result, stored_id};

/// The TV app reads all shelves in pages of this size. Others wait only for one page at a time.
pub const PAGE_LIMIT: usize = 5_000;

/// An empty filter shows everything. Physical games are the providers disc and cartridge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Filter {
    pub kind: Option<WorkKind>,
    /// A title with a copy from any of these.
    pub providers: Vec<Provider>,
    pub available: bool,
    pub query: String,
    /// Shows only the titles that the owner took off the shelves, instead of all others.
    pub hidden: bool,
}

/// Where the next page starts. Only good for the same filter and an unchanged library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    generation: i64,
    filter: Filter,
    sort_title: String,
    id: Id,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub cards: Vec<WorkCard>,
    pub generation: i64,
    pub next: Option<Cursor>,
}

/// A game that left the account, and is not installed, has no place on the shelves.
const IS_HERE: &str =
    " AND EXISTS (SELECT 1 FROM sources s WHERE s.work_id = w.id AND (s.owned IS NOT 0
    OR EXISTS (SELECT 1 FROM installations i WHERE i.source_id = s.id AND i.available = 1)))";

const CARD: &str = "SELECT w.id, w.kind, w.title, w.sort_title,
    (SELECT group_concat(DISTINCT s.provider) FROM sources s WHERE s.work_id = w.id),
    EXISTS (SELECT 1 FROM sources s JOIN installations i ON i.source_id = s.id
        WHERE s.work_id = w.id AND i.available = 1),
    (SELECT a.asset_id FROM work_assets a
        WHERE a.work_id = w.id AND a.role = 'cover' ORDER BY a.asset_id LIMIT 1),
    (SELECT h.id FROM histories h WHERE h.work_id = w.id AND h.active_revision IS NOT NULL)
    FROM works w WHERE true";

impl Library {
    /// Titles by sort title, then ID. `limit` is at most `PAGE_LIMIT`.
    pub async fn browse(
        &mut self,
        filter: &Filter,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<Page> {
        let limit = limit.clamp(1, PAGE_LIMIT);
        let mut tx = self.db.begin().await?;
        let generation = sqlx::query_scalar("SELECT generation FROM library_state")
            .fetch_one(&mut *tx)
            .await?;
        if after.is_some_and(|after| after.generation != generation || after.filter != *filter) {
            return Err(LibraryError::StalePage);
        }
        let mut query = QueryBuilder::<Sqlite>::new(CARD);
        query.push(" AND w.hidden = ").push_bind(filter.hidden);
        query.push(IS_HERE);
        if let Some(kind) = filter.kind {
            query.push(" AND w.kind = ").push_bind(kind.as_str());
        }
        if !filter.providers.is_empty() {
            let mut count = QueryBuilder::new("SELECT 1 FROM sources WHERE provider IN (");
            push_providers(&mut count, &filter.providers);
            let few = is_few(&mut tx, count).await?;
            query.push(if few {
                " AND w.id IN ("
            } else {
                " AND EXISTS ("
            });
            query.push("SELECT s.work_id FROM sources s WHERE s.provider IN (");
            push_providers(&mut query, &filter.providers);
            query.push(if few { ")" } else { " AND s.work_id = w.id)" });
        }
        if filter.available {
            let installed = "FROM installations i JOIN sources s ON s.id = i.source_id
                WHERE i.available = 1";
            let few = is_few(&mut tx, QueryBuilder::new(format!("SELECT 1 {installed}"))).await?;
            if few {
                query.push(format!(" AND w.id IN (SELECT s.work_id {installed})"));
            } else {
                query.push(format!(
                    " AND EXISTS (SELECT 1 {installed} AND s.work_id = w.id)"
                ));
            }
        }
        let words = sort_title(&filter.query);
        if !words.is_empty() {
            query
                .push(" AND instr(w.sort_title, ")
                .push_bind(words)
                .push(") > 0");
        }
        if let Some(after) = after {
            query
                .push(" AND (w.sort_title, w.id) > (")
                .push_bind(after.sort_title.clone())
                .push(", ")
                .push_bind(after.id.to_string())
                .push(")");
        }
        query
            .push(" ORDER BY w.sort_title, w.id LIMIT ")
            // One more, to know whether another page follows.
            .push_bind(i64::try_from(limit + 1).unwrap_or(i64::MAX));
        let rows = query.build().fetch_all(&mut *tx).await?;
        let cards = rows
            .iter()
            .take(limit)
            .map(card)
            .collect::<Result<Vec<_>>>()?;
        let next = match (rows.len() > limit, rows.get(limit - 1)) {
            (true, Some(last)) => Some(Cursor {
                generation,
                filter: filter.clone(),
                sort_title: last.try_get(3)?,
                id: stored_id(last.try_get(0)?)?,
            }),
            _ => None,
        };
        Ok(Page {
            cards,
            generation,
            next,
        })
    }

    /// One title with its editions and copies.
    pub async fn work(
        &mut self,
        work: &Id,
        profile: &Id,
    ) -> Result<Option<(WorkCard, WorkDetail)>> {
        let mut tx = self.db.begin().await?;
        let mut query = QueryBuilder::<Sqlite>::new(CARD);
        query.push(" AND w.id = ").push_bind(work.as_str());
        let Some(row) = query.build().fetch_optional(&mut *tx).await? else {
            return Ok(None);
        };
        let about = about(&mut tx, work).await?;
        let summary: Option<String> = sqlx::query_scalar("SELECT summary FROM works WHERE id = ?")
            .bind(work.as_str())
            .fetch_one(&mut *tx)
            .await?;
        let sources = sqlx::query(
            "SELECT id, edition_id, provider, EXISTS (
                 SELECT 1 FROM installations i WHERE i.source_id = s.id AND i.available = 1)
             FROM sources s WHERE work_id = ? ORDER BY id",
        )
        .bind(work.as_str())
        .fetch_all(&mut *tx)
        .await?;
        let sources = sources
            .iter()
            .map(|row| {
                Ok(SourceSummary {
                    id: stored_id(row.try_get(0)?)?,
                    edition_id: stored_id(row.try_get(1)?)?,
                    provider: provider(row.try_get(2)?)?,
                    available: row.try_get(3)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let editions = sqlx::query("SELECT id, label FROM editions WHERE work_id = ? ORDER BY id")
            .bind(work.as_str())
            .fetch_all(&mut *tx)
            .await?;
        let editions = editions
            .iter()
            .map(|row| {
                let id = stored_id(row.try_get(0)?)?;
                Ok(EditionSummary {
                    available: sources
                        .iter()
                        .any(|source| source.edition_id == id && source.available),
                    label: row.try_get(1)?,
                    id,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let backdrop: Option<String> = sqlx::query_scalar(
            "SELECT asset_id FROM work_assets WHERE work_id = ? AND role = 'backdrop'
             ORDER BY asset_id LIMIT 1",
        )
        .bind(work.as_str())
        .fetch_optional(&mut *tx)
        .await?;
        let detail = WorkDetail {
            summary: summary.or_else(|| about.as_ref()?.description.clone()),
            about,
            backdrop_id: backdrop.map(stored_id).transpose()?,
            next_id: next(&mut tx, work, profile).await?,
            editions,
            sources,
        };
        Ok(Some((card(&row)?, detail)))
    }

    /// Takes a title off the shelves, or puts it back.
    pub async fn hide(&mut self, work: &Id, hidden: bool) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let changed = sqlx::query("UPDATE works SET hidden = ? WHERE id = ?")
            .bind(hidden)
            .bind(work.as_str())
            .execute(&mut *tx)
            .await?;
        if changed.rows_affected() == 0 {
            return Err(LibraryError::NotFound);
        }
        bump(&mut tx).await?;
        Ok(tx.commit().await?)
    }

    /// The title and copy that a provider knows under this ID.
    pub async fn copy_of(
        &mut self,
        provider: Provider,
        external: &str,
    ) -> Result<Option<(Id, Id)>> {
        let row =
            sqlx::query("SELECT work_id, id FROM sources WHERE provider = ? AND external_id = ?")
                .bind(provider.as_str())
                .bind(external)
                .fetch_optional(&mut self.db)
                .await?;
        row.map(|row| Ok((stored_id(row.try_get(0)?)?, stored_id(row.try_get(1)?)?)))
            .transpose()
    }

    /// What a profile started last, newest first.
    pub async fn recent(&mut self, profile: &Id, limit: usize) -> Result<Vec<WorkCard>> {
        let mut query = QueryBuilder::<Sqlite>::new("WITH played AS (");
        query
            .push(PLAYED)
            .push_bind(profile.as_str())
            .push(PLAYED_END)
            .push(") ")
            .push(CARD.replace(
                "WHERE true",
                "JOIN played p ON p.work_id = w.id WHERE w.hidden = 0",
            ))
            .push(IS_HERE)
            .push(" ORDER BY p.last DESC, w.id LIMIT ")
            .push_bind(i64::try_from(limit.min(PAGE_LIMIT)).unwrap_or(0));
        let rows = query.build().fetch_all(&mut self.db).await?;
        rows.iter().map(card).collect()
    }
}

const PLAYED: &str = "SELECT work_id, max(updated_ms) AS last FROM launch_intents
    WHERE state IN ('handed_off', 'running', 'ended', 'unknown') AND profile_id = ";
const PLAYED_END: &str = " GROUP BY work_id";

/// The first other title that can start: recent ones first, then browsing order.
async fn next(db: &mut SqliteConnection, work: &Id, profile: &Id) -> Result<Option<Id>> {
    const STARTS: &str = "w.id <> ?1 AND w.hidden = 0 AND EXISTS (
        SELECT 1 FROM sources s JOIN installations i ON i.source_id = s.id
        WHERE s.work_id = w.id AND i.available = 1)";
    let recent = format!(
        "SELECT w.id FROM ({PLAYED} ?2 {PLAYED_END}) p JOIN works w ON w.id = p.work_id
         WHERE {STARTS} ORDER BY p.last DESC, w.id LIMIT 1"
    );
    let any =
        format!("SELECT w.id FROM works w WHERE {STARTS} ORDER BY w.sort_title, w.id LIMIT 1");
    for query in [recent, any] {
        let mut found =
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(query.clone())).bind(work.as_str());
        if query.contains("?2") {
            found = found.bind(profile.as_str());
        }
        if let Some(id) = found.fetch_optional(&mut *db).await? {
            return Ok(Some(stored_id(id)?));
        }
    }
    Ok(None)
}

/// Whether a filter matches so few copies that listing them beats walking the shelves in order.
async fn is_few(db: &mut SqliteConnection, mut copies: QueryBuilder<Sqlite>) -> Result<bool> {
    const FEW: i64 = 2000;
    copies.push(" LIMIT 1 OFFSET ").push_bind(FEW);
    Ok(copies.build().fetch_optional(db).await?.is_none())
}

fn push_providers(query: &mut QueryBuilder<Sqlite>, providers: &[Provider]) {
    let mut list = query.separated(", ");
    for provider in providers {
        list.push_bind(provider.as_str());
    }
    query.push(")");
}

fn card(row: &SqliteRow) -> Result<WorkCard> {
    let kind: String = row.try_get(1)?;
    let providers: Option<String> = row.try_get(4)?;
    let mut providers = providers
        .iter()
        .flat_map(|list| list.split(','))
        .map(|name| provider(name.to_owned()))
        .collect::<Result<Vec<_>>>()?;
    providers.sort();
    let optional = |index: usize| -> Result<Option<Id>> {
        row.try_get::<Option<String>, _>(index)?
            .map(stored_id)
            .transpose()
    };
    Ok(WorkCard {
        id: stored_id(row.try_get(0)?)?,
        kind: serde_json::from_value(kind.into())?,
        title: row.try_get(2)?,
        providers,
        available: row.try_get(5)?,
        art_id: optional(6)?,
        history_id: optional(7)?,
    })
}

pub(crate) fn provider(name: String) -> Result<Provider> {
    Ok(serde_json::from_value(name.into())?)
}
