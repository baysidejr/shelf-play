//! Previews and simulations with the real Godot. `tools/check.sh` runs this after installing it:
//! `cargo test -p theme-mcp --test preview -- --ignored`

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use rmcp::model::{CallToolRequestParams, CallToolResult, Tool};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Value, json};
use tokio::process::Command;

fn sample(path: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    serde_json::from_str(&fs::read_to_string(root.join(path)).unwrap()).unwrap()
}

/// The program to test: the one in `THEME_MCP`, such as that of a finished build, or this build's.
fn program() -> PathBuf {
    let built = env!("CARGO_BIN_EXE_theme-mcp").into();
    std::env::var_os("THEME_MCP").map_or(built, PathBuf::from)
}

/// A real client, connected to a new workspace. It checks every reply against the tool's schema.
struct Client {
    directory: PathBuf,
    session: RunningService<RoleClient, ()>,
    tools: Vec<Tool>,
    operations: AtomicU32,
}

impl Client {
    async fn start(name: &str) -> Self {
        let directory =
            Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let mut command = Command::new(program());
        command.arg("--workspace").arg(&directory);
        let transport = TokioChildProcess::new(command).unwrap();
        let session = ().serve(transport).await.unwrap();
        Self {
            directory,
            tools: session.list_all_tools().await.unwrap(),
            session,
            operations: AtomicU32::new(0),
        }
    }

    async fn call(&self, tool: &str, arguments: Value) -> (CallToolResult, Value) {
        let request = CallToolRequestParams::new(tool.to_owned())
            .with_arguments(arguments.as_object().unwrap().clone());
        let result: CallToolResult = self.session.call_tool(request).await.unwrap();
        let content = result.structured_content.clone().unwrap();
        let schema = self.tools.iter().find(|known| known.name == tool).unwrap();
        let schema = json!(schema.output_schema.as_ref().unwrap());
        let schema = jsonschema::validator_for(&schema).unwrap();
        assert!(schema.is_valid(&content), "{tool}: {content}");
        (result, content)
    }

    async fn ok(&self, tool: &str, arguments: Value) -> Value {
        let (_, content) = self.call(tool, arguments).await;
        assert_eq!(content["ok"], true, "{tool}: {content}");
        content
    }

    fn operation(&self) -> String {
        format!(
            "operation-{}",
            self.operations.fetch_add(1, Ordering::Relaxed)
        )
    }

    async fn create(&self, project: &str, kind: &str) {
        let create = json!({
            "projectId": project, "kind": kind, "operationId": self.operation()
        });
        self.ok("studio_create", create).await;
    }

    /// Returns the new revision.
    async fn apply(&self, project: &str, base: u64, changes: Value) -> u64 {
        let batch = json!({
            "projectId": project, "baseRevision": base, "operationId": self.operation(),
            "changes": changes
        });
        self.ok("studio_apply", batch).await["revision"]
            .as_u64()
            .unwrap()
    }
}

fn with(target: &Value, more: &Value) -> Value {
    let mut all = target.as_object().unwrap().clone();
    all.extend(more.as_object().unwrap().clone());
    all.into()
}

/// Set `EXPECT_PICTURES` where there is a renderer. Without one, only the refusal is checked.
fn has_pictures(seen: &Value) -> bool {
    if seen["ok"] == true {
        return true;
    }
    assert_eq!(seen["code"], "PREVIEW_UNAVAILABLE");
    assert!(std::env::var_os("EXPECT_PICTURES").is_none(), "no picture");
    println!("There is no renderer, so no picture was checked.");
    false
}

fn picture(reply: &CallToolResult) -> &str {
    let image = reply.content[1].as_image().unwrap();
    assert_eq!(image.mime_type, "image/png");
    &image.data
}

#[tokio::test]
#[ignore = "needs Godot and an imported project"]
async fn a_client_can_walk_through_and_see_a_theme() {
    let client = Client::start("preview").await;
    for step in sample("fixtures/mcp/stadia.mcp-calls.json")
        .as_array()
        .unwrap()
    {
        let name = step["name"].as_str().unwrap();
        if name == "studio_create" || name == "studio_apply" {
            client.call(name, step["arguments"].clone()).await;
        }
    }

    let mut walk = json!({
        "projectId": "stadia", "revision": 2, "fixture": "mixed", "screenId": "home",
        "inputs": ["down", "ok", "down", "ok", "back", "back", "play"]
    });
    let (_, walked) = client.call("studio_simulate", walk.clone()).await;
    let trace = walked["trace"].as_array().unwrap();
    let route = trace.iter().map(|step| {
        let [screen, node] = ["screenId", "nodeId"].map(|key| step[key].as_str().unwrap());
        format!("{screen}/{node}")
    });
    let expected = sample("fixtures/mcp/expected.json")["route"].clone();
    assert_eq!(json!(route.take(6).collect::<Vec<_>>()), expected);
    assert_eq!(trace[6]["intents"], json!(["launch_selection steel-sky"]));

    // AC-16: nothing here is connected to a reader, a player or a drive.
    let physical = json!({"inputs": ["play", "tag", "backup"]});
    let recorded = client.ok("studio_simulate", with(&walk, &physical)).await;
    let intents: Vec<_> = recorded["trace"]
        .as_array()
        .unwrap()
        .iter()
        .map(|step| step["intents"][0].as_str().unwrap())
        .collect();
    assert_eq!(intents, ["launch_selection steel-sky", "tag", "backup"]);

    walk["screenId"] = "nowhere".into();
    let (_, refused) = client.call("studio_simulate", walk).await;
    assert_eq!(refused["code"], "INVALID_ARGUMENTS");

    let look = json!({
        "projectId": "stadia", "revision": 2, "fixture": "mixed", "screenId": "home",
        "width": 1920, "height": 1080, "timeMs": 500
    });
    let (reply, seen) = client.call("studio_preview", look.clone()).await;
    if has_pictures(&seen) {
        assert_eq!(seen["focus"], "home/play");
        let play = json!({"id": "play", "rect": [656, 450, 144, 144]});
        assert!(seen["bounds"].as_array().unwrap().contains(&play));
        // The clock is fixed, so the same request always draws the same picture.
        let (again, _) = client.call("studio_preview", look).await;
        assert!(picture(&again) == picture(&reply));
    }
    client.session.cancel().await.unwrap();
}

#[tokio::test]
#[ignore = "needs Godot and an imported project"]
async fn a_theme_exports_once_every_sample_works() {
    let client = Client::start("export").await;
    let assets = client.directory.join("assets");
    fs::create_dir_all(&assets).unwrap();
    let mut document = sample("themes/stadia.theme.json");
    client.create("stadia", "theme").await;
    let write = json!([{"op": "set_document", "document": document}]);
    let good = client.apply("stadia", 0, write).await;
    let export = |revision: u64, operation: &str| {
        json!({
            "projectId": "stadia", "revision": revision, "operationId": operation
        })
    };
    let done = client.ok("studio_export", export(good, "pack")).await;
    assert_eq!(done["packageId"], "stadia");
    let package = client.directory.join("packages/stadia-1.mctheme");
    let first = fs::read(&package).unwrap();
    client.ok("studio_export", export(good, "again")).await;
    assert!(fs::read(&package).unwrap() == first);

    // Play is disabled when there is nothing to play, so an empty library leaves no way in.
    let home = &mut document["screens"][0];
    home["initial"] = "play".into();
    home["nodes"]
        .as_array_mut()
        .unwrap()
        .retain(|node| node["id"] == "play");
    home["nodes"][0].as_object_mut().unwrap().remove("nav");
    let write = json!([{"op": "set_document", "document": document}]);
    let stuck = client.apply("stadia", good, write).await;
    let (_, refused) = client.call("studio_export", export(stuck, "stuck")).await;
    assert_eq!(refused["code"], "PACKAGE_INVALID", "{refused}");
    assert_eq!(refused["issues"][0]["path"], "/screens/0");
    assert!(
        refused["issues"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("NO_FOCUS")
    );
    let left = fs::read_dir(client.directory.join("packages")).unwrap();
    assert_eq!(left.count(), 1, "nothing else was written");
    client.session.cancel().await.unwrap();
}

/// A picture that a person approved appears in a preview, and nothing else does.
#[tokio::test]
#[ignore = "needs Godot and an imported project"]
async fn a_preview_shows_approved_pictures() {
    let client = Client::start("pictures").await;
    let assets = client.directory.join("assets");
    fs::create_dir_all(&assets).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::copy(
        root.join("fixtures/art/orbit-art.webp"),
        assets.join("box.webp"),
    )
    .unwrap();

    let mut document = sample("themes/stadia.theme.json");
    client.create("pictures", "theme").await;
    let bound = json!([{"op": "set_document", "document": document}]);
    let bound = client.apply("pictures", 0, bound).await;
    let art = document["screens"][0]["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|node| node["id"] == "art")
        .unwrap();
    let art = art.as_object_mut().unwrap();
    art.remove("bind");
    art.insert("assetId".into(), "box".into());
    let fixed = json!([{"op": "set_document", "document": document}]);
    let fixed = client.apply("pictures", bound, fixed).await;

    let look = |revision: u64, fixture: &str| {
        json!({
            "projectId": "pictures", "revision": revision, "fixture": fixture,
            "screenId": "home", "width": 1280, "height": 720, "timeMs": 500
        })
    };
    let (without, seen) = client.call("studio_preview", look(bound, "no-art")).await;
    if has_pictures(&seen) {
        let (with_library, _) = client.call("studio_preview", look(bound, "mixed")).await;
        let (with_theme, _) = client.call("studio_preview", look(fixed, "no-art")).await;
        assert!(picture(&without) != picture(&with_library), "library art");
        assert!(picture(&without) != picture(&with_theme), "theme art");
    }
    client.session.cancel().await.unwrap();
}

/// A history shows in the built-in theme, whichever game the sample would have selected.
#[tokio::test]
#[ignore = "needs Godot and an imported project"]
async fn a_client_can_walk_through_and_see_a_history() {
    let client = Client::start("history").await;
    let mut story = sample("stories/steel-story.json");
    story["workId"] = "lantern".into();
    client.create("steel-story", "history").await;
    let write = json!([{"op": "set_document", "document": story}]);
    let revision = client.apply("steel-story", 0, write).await;
    let walk = |revision: u64, screen: &str| {
        json!({
            "projectId": "steel-story", "revision": revision, "fixture": "mixed",
            "screenId": screen, "inputs": ["right", "ok"]
        })
    };
    let walked = client
        .ok("studio_simulate", walk(revision, "history"))
        .await;
    assert_eq!(walked["trace"][0]["selected"], "original-release");
    assert_eq!(walked["trace"][1]["screenId"], "event");
    for refused in [walk(0, "history"), walk(revision, "lobby")] {
        let (_, reply) = client.call("studio_simulate", refused).await;
        assert_eq!(reply["code"], "INVALID_ARGUMENTS", "{reply}");
    }

    let look = json!({
        "projectId": "steel-story", "revision": revision, "fixture": "mixed",
        "screenId": "event", "width": 1280, "height": 720, "timeMs": 500
    });
    let (_, seen) = client.call("studio_preview", look).await;
    if has_pictures(&seen) {
        assert!(seen["focus"].as_str().unwrap().starts_with("event/"));
    }
    client.session.cancel().await.unwrap();
}

/// All six Stadia screens, from an empty project, one control at a time.
/// `godot/tests/run_studio.gd` builds them with Studio's pointer and fields, and compares them with
/// the same example.
#[tokio::test]
#[ignore = "needs Godot and an imported project"]
async fn a_client_can_build_stadia_from_nothing() {
    let client = Client::start("build").await;
    let example = sample("themes/stadia.theme.json");
    client.create("example", "theme").await;
    client
        .apply(
            "example",
            0,
            json!([{"op": "set_document", "document": example}]),
        )
        .await;

    // A document needs one control that takes focus, so each screen starts with its first one.
    let mut revision = 0;
    client.create("built", "theme").await;
    let mut start = example.clone();
    start["screens"] = json!([]);
    for screen in example["screens"].as_array().unwrap() {
        let nodes = screen["nodes"].as_array().unwrap();
        let unlinked = |node: &Value| {
            let mut node = node.clone();
            node.as_object_mut().unwrap().remove("nav");
            node
        };
        let first = nodes
            .iter()
            .find(|node| node["id"] == screen["initial"])
            .unwrap();
        let empty = json!({
            "id": screen["id"], "initial": screen["initial"], "nodes": [unlinked(first)]
        });
        let change = if revision == 0 {
            start["screens"] = json!([empty]);
            json!({"op": "set_document", "document": start})
        } else {
            json!({"op": "put_screen", "screen": empty})
        };
        revision = client.apply("built", revision, json!([change])).await;
        // Place each control in front of the last one, and link them once they all exist.
        for node in nodes {
            let id = &node["id"];
            let mut changes = vec![];
            if *id == screen["initial"] {
                // It is already there, behind everything placed so far.
                changes.push(json!({
                    "op": "remove_node", "screenId": screen["id"], "nodeId": id
                }));
            }
            changes.push(json!({
                "op": "put_node", "screenId": screen["id"], "node": unlinked(node)
            }));
            revision = client.apply("built", revision, json!(changes)).await;
        }
        for node in nodes.iter().filter(|node| node.get("nav").is_some()) {
            let change = json!({"op": "put_node", "screenId": screen["id"], "node": node});
            revision = client.apply("built", revision, json!([change])).await;
        }
    }

    let example_at = json!({"projectId": "example", "revision": 1, "fixture": "mixed"});
    let built_at = json!({"projectId": "built", "revision": revision, "fixture": "mixed"});
    let report = client.ok("studio_validate", built_at.clone()).await;
    assert_eq!(report["issues"], json!([]));
    let expected = client.ok("studio_validate", example_at.clone()).await;
    assert_eq!(report["digest"], expected["digest"], "the content matches");

    // Open a card, then its third highlight. Press Play there and go back to the same card.
    let inputs = json!({"screenId": "home", "inputs": [
        "down", "ok", "down", "right", "right", "ok", "down", "ok", "back", "back"
    ]});
    let walked = client.ok("studio_simulate", with(&built_at, &inputs)).await;
    let trace = walked["trace"].as_array().unwrap();
    assert_eq!(trace[5]["screenId"], "event");
    assert_eq!(trace[7]["intents"], json!(["play_event steel-sky"]));
    let intents = trace
        .iter()
        .map(|step| step["intents"].as_array().unwrap().len());
    assert_eq!(intents.sum::<usize>(), 1, "nothing else was asked for");
    assert_eq!(trace[9], trace[0], "Back returns to the same card");
    let expected = client
        .ok("studio_simulate", with(&example_at, &inputs))
        .await;
    assert_eq!(walked["trace"], expected["trace"], "the focus matches");

    for screen in example["screens"].as_array().unwrap() {
        let screen = &screen["id"];
        let view = json!({"screenId": screen, "width": 1280, "height": 720, "timeMs": 500});
        let (built, seen) = client.call("studio_preview", with(&built_at, &view)).await;
        if !has_pictures(&seen) {
            break;
        }
        let (expected, _) = client
            .call("studio_preview", with(&example_at, &view))
            .await;
        assert!(
            picture(&built) == picture(&expected),
            "{screen} looks the same"
        );
    }

    // AC-13: the designer opens it in Studio and makes the title narrower.
    let edited = studio_core::godot()
        .unwrap()
        .args(["--headless", "--script", "res://tests/designer_edit.gd"])
        .arg("--")
        .arg(&client.directory)
        .arg("built")
        .output()
        .await
        .unwrap();
    assert!(edited.status.success(), "{edited:?}");
    let compared = json!({
        "projectId": "built", "fromRevision": revision, "toRevision": revision + 1
    });
    let compared = client.ok("studio_diff", compared).await;
    let expected = json!([{
        "path": "home/title/@rect", "before": [80, 608, 1040, 96], "after": [80, 608, 1000, 96]
    }]);
    assert_eq!(compared["changes"], expected);
    client.session.cancel().await.unwrap();
}
