use serde_json::{Map, Value, json};

use crate::Result;

const DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";
const ID_PATTERN: &str = "^[a-z][a-z0-9-]*$";
const COLOR_PATTERN: &str = "^#[0-9A-Fa-f]{6}$";

pub fn theme(catalog: &Value) -> Value {
    let mut schema = Map::new();
    schema.insert("$schema".into(), DRAFT.into());
    schema.insert("title".into(), "Media Center • theme v1".into());
    schema.extend(object(catalog, "theme"));
    schema.into()
}

fn object(catalog: &Value, name: &str) -> Map<String, Value> {
    let fields = catalog["objects"][name].as_object().unwrap();
    let properties: Map<_, _> = fields
        .iter()
        .map(|(key, field)| (key.clone(), property(catalog, field)))
        .collect();
    let required: Vec<_> = fields
        .iter()
        .filter(|(_, field)| field["required"] == true)
        .map(|(key, _)| key.as_str())
        .collect();
    let mut schema = Map::new();
    schema.insert("type".into(), "object".into());
    schema.insert("properties".into(), properties.into());
    schema.insert("additionalProperties".into(), false.into());
    schema.insert("required".into(), required.into());
    if name == "node" {
        schema.insert("allOf".into(), node_rules(catalog, fields).into());
    }
    schema
}

/// Rules that depend on a node's kind.
fn node_rules(catalog: &Value, fields: &Map<String, Value>) -> Vec<Value> {
    let mut rules = Vec::new();
    for (kind, component) in catalog["components"].as_object().unwrap() {
        let requires = &component["requires"];
        if requires.as_array().is_some_and(|list| !list.is_empty()) {
            rules.push(json!({
                "if": {"properties": {"kind": {"const": kind}}},
                "then": {"required": requires},
            }));
        }
    }
    for (key, field) in fields {
        if let Some(kinds) = field.get("kinds") {
            rules.push(json!({
                "if": {"required": [key]},
                "then": {"properties": {"kind": {"enum": kinds}}},
            }));
        }
    }
    rules
}

fn property(catalog: &Value, field: &Value) -> Value {
    let mut schema = match field["type"].as_str().unwrap() {
        "const" => constant(&field["value"]),
        "id" => json!({"type": "string", "minLength": 1, "maxLength": 64, "pattern": ID_PATTERN}),
        "string" => {
            json!({"type": "string", "minLength": field["min"], "maxLength": field["max"]})
        }
        "integer" => {
            json!({"type": "integer", "minimum": field["min"], "maximum": field["max"]})
        }
        "boolean" => json!({"type": "boolean"}),
        "color" => json!({"type": "string", "pattern": COLOR_PATTERN}),
        "rect" => rect(&catalog["objects"]["theme"]["canvas"]["value"]),
        "enum" => json!({"enum": enum_values(catalog, field["of"].as_str().unwrap())}),
        "object" => object(catalog, field["of"].as_str().unwrap()).into(),
        "array" => json!({
            "type": "array",
            "items": object(catalog, field["of"].as_str().unwrap()),
            "minItems": field["min"],
            "maxItems": field["max"],
        }),
        other => panic!("unknown field type {other}"),
    };
    let unit = field["unit"].as_str().map(|unit| format!(" Unit: {unit}."));
    let doc = field["doc"].as_str().unwrap();
    schema["description"] = format!("{doc}{}", unit.unwrap_or_default()).into();
    if let Some(default) = field.get("default") {
        schema["default"] = default.clone();
    }
    schema
}

fn constant(value: &Value) -> Value {
    match value.as_array() {
        Some(items) => tuple(items.iter().map(|item| json!({"const": item})).collect()),
        None => json!({"const": value}),
    }
}

fn rect(canvas: &Value) -> Value {
    let size = |axis: usize| canvas[axis].as_i64().unwrap();
    let range = |min: i64, max: i64| json!({"type": "integer", "minimum": min, "maximum": max});
    tuple(vec![
        range(0, size(0) - 1),
        range(0, size(1) - 1),
        range(1, size(0)),
        range(1, size(1)),
    ])
}

fn tuple(items: Vec<Value>) -> Value {
    json!({
        "type": "array",
        "minItems": items.len(),
        "maxItems": items.len(),
        "prefixItems": items,
        "items": false,
    })
}

pub fn enum_values(catalog: &Value, name: &str) -> Vec<Value> {
    match name {
        "component" => catalog["components"]
            .as_object()
            .unwrap()
            .keys()
            .map(|key| key.as_str().into())
            .collect(),
        _ => catalog["enums"][name].as_array().unwrap().clone(),
    }
}

/// The short list an author reads first, as `studio_describe` returns it.
pub fn capabilities(catalog: &Value) -> Value {
    let values = |name| enum_values(catalog, name);
    json!({
        "catalogVersion": catalog["catalogVersion"],
        "components": values("component"),
        "presets": values("preset"),
        "actions": values("action"),
        "bindings": values("binding"),
        "navigation": values("destination"),
        "fixtures": values("fixture"),
        "editableKinds": values("editableKind"),
        "activation": false,
    })
}

/// Replaces each `{"$embed": name}` in the tool template with the schema it names.
pub fn expand_tools(
    template: &Value,
    catalog: &Value,
    theme: &Value,
    history: &Value,
) -> Result<Value> {
    Ok(match template {
        Value::Object(map) => {
            if let Some(name) = map.get("$embed").and_then(Value::as_str) {
                return embed(name, catalog, theme, history);
            }
            let mut expanded = Map::new();
            for (key, value) in map {
                expanded.insert(key.clone(), expand_tools(value, catalog, theme, history)?);
            }
            expanded.into()
        }
        Value::Array(items) => items
            .iter()
            .map(|item| expand_tools(item, catalog, theme, history))
            .collect::<Result<Vec<_>>>()?
            .into(),
        other => other.clone(),
    })
}

fn embed(name: &str, catalog: &Value, theme: &Value, history: &Value) -> Result<Value> {
    if let Some(name) = name.strip_prefix("enum.") {
        return Ok(json!({"enum": enum_values(catalog, name)}));
    }
    let found = match name {
        "theme" => Some(theme),
        "theme.screen" => theme.pointer("/properties/screens/items"),
        "theme.node" => theme.pointer("/properties/screens/items/properties/nodes/items"),
        "history" => Some(history),
        "history.event" => history.pointer("/properties/chapters/items/properties/events/items"),
        _ => None,
    };
    Ok(found.ok_or(format!("unknown embed {name}"))?.clone())
}
