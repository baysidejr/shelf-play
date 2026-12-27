//! What a client can learn without opening a project. All of it is built in, so it works offline.

use std::sync::LazyLock;

use rmcp::model::{Prompt, PromptArgument, Resource, Tool};
use serde_json::{Map, Value, json};

const GUIDE: &str = include_str!("../../../catalog/guide.md");

static CATALOG: LazyLock<Value> =
    LazyLock::new(|| parse(include_str!("../../../catalog/theme-catalog.json")));
static VOCABULARY: LazyLock<Value> =
    LazyLock::new(|| parse(include_str!("../../../catalog/vocabulary.json")));

/// Tools that need a renderer or the packager. They are left out until those exist.
const NOT_YET: [&str; 3] = ["studio_preview", "studio_simulate", "studio_export"];

pub static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let mut published = parse(include_str!("../../../schemas/mcp-tools.json"));
    let tools: Vec<Tool> = serde_json::from_value(published["tools"].take())
        .expect("the published tools match the protocol");
    tools
        .into_iter()
        .filter(|tool| !NOT_YET.contains(&&*tool.name))
        .collect()
});

/// Resource address, `studio_describe` topic and title.
const RESOURCES: [(&str, &str, &str); 8] = [
    ("studio://guide/start", "start", "How to design a theme"),
    (
        "studio://catalog/components",
        "components",
        "Controls and their properties",
    ),
    ("studio://schema/theme/1", "theme-schema", "Theme schema"),
    (
        "studio://schema/history/1",
        "history-schema",
        "Game history schema",
    ),
    ("studio://fixtures/mixed", "fixtures", "Sample libraries"),
    (
        "studio://recipes/stadia",
        "stadia",
        "The Stadia theme, a complete example",
    ),
    ("studio://errors", "errors", "Errors and how to recover"),
    ("studio://assets", "assets", "Approved assets"),
];

/// The answer for every topic except `assets`, which depends on the workspace.
pub fn topic(name: &str) -> Option<Value> {
    let catalog = &*CATALOG;
    let words = &*VOCABULARY;
    Some(match name {
        "start" => json!({ "guide": GUIDE }),
        "capabilities" => parse(include_str!("../../../schemas/capabilities.json")),
        "components" => json!({
            "components": catalog["components"],
            "properties": catalog["objects"],
            "choices": catalog["enums"],
            "bindings": words["bindings"],
        }),
        "actions" => json!({ "actions": words["actions"] }),
        "fixtures" => json!({
            "fixtures": words["fixtures"],
            "mixed": parse(include_str!("../../../fixtures/mixed.fixture.json")),
        }),
        "theme-schema" => {
            json!({ "schema": parse(include_str!("../../../schemas/theme.schema.json")) })
        }
        "history-schema" => {
            json!({ "schema": parse(include_str!("../../../schemas/history.schema.json")) })
        }
        "stadia" => json!({
            "about": "Six screens with a 3-to-1 Home layout. Use it to learn the format. Build what the person asked for.",
            "document": parse(include_str!("../../../themes/stadia.theme.json")),
        }),
        "errors" => json!({ "errors": words["errors"], "issues": words["issues"] }),
        _ => return None,
    })
}

pub fn resources() -> Vec<Resource> {
    RESOURCES
        .iter()
        .map(|(uri, topic, title)| {
            let media_type = if *topic == "start" {
                "text/markdown"
            } else {
                "application/json"
            };
            Resource::new(*uri, *topic)
                .with_title(*title)
                .with_mime_type(media_type)
        })
        .collect()
}

pub fn resource_topic(uri: &str) -> Option<&'static str> {
    let found = RESOURCES.iter().find(|(known, _, _)| *known == uri)?;
    Some(found.1)
}

/// A topic as the text of a resource: the guide as Markdown, anything else as JSON.
pub fn as_text(data: &Value) -> String {
    match data["guide"].as_str() {
        Some(guide) => guide.to_owned(),
        None => data.to_string(),
    }
}

pub fn prompts() -> Vec<Prompt> {
    let project = || {
        PromptArgument::new("projectId")
            .with_description("The project's ID")
            .with_required(true)
    };
    let idea = PromptArgument::new("idea")
        .with_description("What the theme should look and feel like")
        .with_required(true);
    vec![
        Prompt::new(
            "create_theme",
            Some("Design a new theme from a blank project"),
            Some(vec![project(), idea]),
        ),
        Prompt::new(
            "repair_navigation",
            Some("Make every control reachable with the remote"),
            Some(vec![project()]),
        ),
        Prompt::new(
            "review_history",
            Some("Check a game history's dates and sources"),
            Some(vec![project()]),
        ),
    ]
}

/// The text of a prompt, or the name of an argument that is missing.
pub fn prompt(name: &str, arguments: &Map<String, Value>) -> Option<Result<String, String>> {
    let prompt = prompts().into_iter().find(|prompt| prompt.name == name)?;
    for argument in prompt.arguments.iter().flatten() {
        if !arguments.get(&argument.name).is_some_and(Value::is_string) {
            return Some(Err(argument.name.clone()));
        }
    }
    let project = arguments["projectId"].as_str().unwrap_or_default();
    Some(Ok(match name {
        "create_theme" => format!(
            "Read studio_describe topic \"start\" and follow it. Create the project \"{project}\" and design a theme for this idea:\n\n{}\n\nBuild Home first, validate it, then add the other screens.",
            arguments["idea"].as_str().unwrap_or_default()
        ),
        "repair_navigation" => format!(
            "Read the project \"{project}\" and validate its current revision. For each control that the remote cannot reach, and each link to a missing ID, fix only the nav properties. Pick neighbors by where the controls are on the canvas. Validate again and list the links you changed."
        ),
        _ => format!(
            "Read the history project \"{project}\". Check that each date is no more precise than its source supports, that each event has a source, and that the summaries match the bodies. List what you find with event IDs. Don't change anything until the person agrees."
        ),
    }))
}

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("the built-in reference files are JSON")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn keys(value: &Value) -> BTreeSet<&str> {
        value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    }

    #[test]
    fn every_choice_is_explained() {
        for (choice, words) in [
            ("action", "actions"),
            ("binding", "bindings"),
            ("fixture", "fixtures"),
        ] {
            let offered = CATALOG["enums"][choice].as_array().unwrap();
            let offered = offered
                .iter()
                .map(|value| value.as_str().unwrap())
                .collect();
            assert_eq!(keys(&VOCABULARY[words]), offered, "{choice}");
        }
    }

    #[test]
    fn every_topic_has_an_answer() {
        let describe = TOOLS.iter().find(|tool| tool.name == "studio_describe");
        let topics = &describe.unwrap().input_schema["properties"]["topic"]["enum"];
        for name in topics.as_array().unwrap() {
            let name = name.as_str().unwrap();
            assert!(name == "assets" || topic(name).is_some(), "{name}");
        }
        for (_, name, _) in RESOURCES {
            assert!(topics.as_array().unwrap().contains(&name.into()), "{name}");
        }
    }
}
