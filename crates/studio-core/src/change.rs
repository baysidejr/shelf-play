use serde::Deserialize;
use serde_json::Value;

use crate::Problem;
use crate::document::Kind;

#[derive(Debug, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Change {
    SetDocument {
        document: Value,
    },
    PutScreen {
        screen: Value,
        before_id: Option<String>,
    },
    PutNode {
        screen_id: String,
        node: Value,
        before_id: Option<String>,
    },
    PutEvent {
        chapter_id: String,
        event: Value,
        before_id: Option<String>,
    },
    RemoveNode {
        screen_id: String,
        node_id: String,
    },
}

impl Change {
    /// Edits the candidate. The caller validates the whole document after the last change.
    pub fn apply(self, kind: Kind, document: &mut Value) -> Result<(), Problem> {
        let wanted = match self {
            Self::SetDocument { .. } => kind,
            Self::PutEvent { .. } => Kind::History,
            _ => Kind::Theme,
        };
        if wanted != kind {
            return Err(Problem::error(
                "",
                format!("This change does not apply to a {} project.", kind.name()),
                "Use a change that matches the project's kind.",
            ));
        }
        match self {
            Self::SetDocument { document: new } => {
                *document = new;
                Ok(())
            }
            Self::PutScreen { screen, before_id } => put(
                list(document, "", "screens")?,
                screen,
                before_id,
                "/screens",
            ),
            Self::PutNode {
                screen_id,
                node,
                before_id,
            } => {
                let (nodes, path) = inner(document, kind, &screen_id)?;
                put(nodes, node, before_id, &path)
            }
            Self::PutEvent {
                chapter_id,
                event,
                before_id,
            } => {
                let (events, path) = inner(document, kind, &chapter_id)?;
                put(events, event, before_id, &path)
            }
            Self::RemoveNode { screen_id, node_id } => {
                let (nodes, path) = inner(document, kind, &screen_id)?;
                let index = position(nodes, &node_id).ok_or_else(|| missing(&path, &node_id))?;
                nodes.remove(index);
                Ok(())
            }
        }
    }
}

fn list<'a>(parent: &'a mut Value, path: &str, name: &str) -> Result<&'a mut Vec<Value>, Problem> {
    parent
        .get_mut(name)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| {
            Problem::error(
                path,
                format!("There is no {name} list to change yet."),
                "Send a complete document with set_document first.",
            )
        })
}

fn inner<'a>(
    document: &'a mut Value,
    kind: Kind,
    id: &str,
) -> Result<(&'a mut Vec<Value>, String), Problem> {
    let (outer, nested) = kind.lists();
    let parents = list(document, "", outer)?;
    let index = position(parents, id).ok_or_else(|| missing(&format!("/{outer}"), id))?;
    let path = format!("/{outer}/{index}/{nested}");
    Ok((list(&mut parents[index], &path, nested)?, path))
}

/// Replaces the item with the same ID where it stands, or adds it at the end. `before` moves it.
fn put(
    items: &mut Vec<Value>,
    item: Value,
    before: Option<String>,
    path: &str,
) -> Result<(), Problem> {
    let id = id_of(&item).map(str::to_owned);
    let current = id.as_deref().and_then(|id| position(items, id));
    let Some(before) = before.filter(|before| id.as_ref() != Some(before)) else {
        match current {
            Some(index) => items[index] = item,
            None => items.push(item),
        }
        return Ok(());
    };
    if position(items, &before).is_none() {
        return Err(missing(path, &before));
    }
    if let Some(index) = current {
        items.remove(index);
    }
    let target = position(items, &before).unwrap_or(items.len());
    items.insert(target, item);
    Ok(())
}

fn position(items: &[Value], id: &str) -> Option<usize> {
    items.iter().position(|item| id_of(item) == Some(id))
}

fn id_of(item: &Value) -> Option<&str> {
    item.get("id").and_then(Value::as_str)
}

fn missing(path: &str, id: &str) -> Problem {
    Problem::error(
        path,
        format!("There is no item with the ID {id:?} here."),
        "Read the current revision and use an ID from it.",
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn order(before: Option<&str>, id: &str) -> Vec<String> {
        let mut items = vec![json!({"id": "a"}), json!({"id": "b"}), json!({"id": "c"})];
        put(&mut items, json!({"id": id}), before.map(Into::into), "").unwrap();
        items.iter().map(|i| id_of(i).unwrap().to_owned()).collect()
    }

    #[test]
    fn put_keeps_appends_or_moves() {
        assert_eq!(order(None, "b"), ["a", "b", "c"]);
        assert_eq!(order(None, "d"), ["a", "b", "c", "d"]);
        assert_eq!(order(Some("a"), "d"), ["d", "a", "b", "c"]);
        assert_eq!(order(Some("c"), "a"), ["b", "a", "c"]);
        assert_eq!(order(Some("a"), "c"), ["c", "a", "b"]);
        assert_eq!(order(Some("b"), "b"), ["a", "b", "c"]);
    }
}
