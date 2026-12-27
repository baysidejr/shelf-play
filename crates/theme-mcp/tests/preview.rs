//! Previews and simulations with the real Godot. `tools/check.sh` runs this after installing it:
//! `cargo test -p theme-mcp --test preview -- --ignored`

use std::fs;
use std::path::Path;

use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::transport::TokioChildProcess;
use serde_json::{Value, json};
use tokio::process::Command;

fn sample(path: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    serde_json::from_str(&fs::read_to_string(root.join(path)).unwrap()).unwrap()
}

/// Set `EXPECT_PICTURES` where there is a renderer. Without one, only the refusal is checked.
#[tokio::test]
#[ignore = "needs Godot and an imported project"]
async fn a_client_can_walk_through_and_see_a_theme() {
    let directory =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("preview-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_theme-mcp"));
    command.arg("--workspace").arg(&directory);
    let transport = TokioChildProcess::new(command).unwrap();
    let session = ().serve(transport).await.unwrap();
    let tools = session.list_all_tools().await.unwrap();
    let call = async |tool: &str, arguments: Value| {
        let request = CallToolRequestParams::new(tool.to_owned())
            .with_arguments(arguments.as_object().unwrap().clone());
        let result: CallToolResult = session.call_tool(request).await.unwrap();
        let content = result.structured_content.clone().unwrap();
        let schema = tools.iter().find(|known| known.name == tool).unwrap();
        let schema = json!(schema.output_schema.as_ref().unwrap());
        let schema = jsonschema::validator_for(&schema).unwrap();
        assert!(schema.is_valid(&content), "{tool}: {content}");
        (result, content)
    };

    for step in sample("fixtures/mcp/stadia.mcp-calls.json")
        .as_array()
        .unwrap()
    {
        let name = step["name"].as_str().unwrap();
        if name == "studio_create" || name == "studio_apply" {
            call(name, step["arguments"].clone()).await;
        }
    }

    let mut walk = json!({
        "projectId": "stadia", "revision": 2, "fixture": "mixed", "screenId": "home",
        "inputs": ["down", "ok", "down", "ok", "back", "back", "play"]
    });
    let (_, walked) = call("studio_simulate", walk.clone()).await;
    let trace = walked["trace"].as_array().unwrap();
    let route = trace.iter().map(|step| {
        let [screen, node] = ["screenId", "nodeId"].map(|key| step[key].as_str().unwrap());
        format!("{screen}/{node}")
    });
    let expected = sample("fixtures/mcp/expected.json")["route"].clone();
    assert_eq!(json!(route.take(6).collect::<Vec<_>>()), expected);
    assert_eq!(trace[6]["intents"], json!(["launch_selection steel-sky"]));

    walk["screenId"] = "nowhere".into();
    let (_, refused) = call("studio_simulate", walk).await;
    assert_eq!(refused["code"], "INVALID_ARGUMENTS");

    let look = json!({
        "projectId": "stadia", "revision": 2, "fixture": "mixed", "screenId": "home",
        "width": 1920, "height": 1080, "timeMs": 500
    });
    let (reply, seen) = call("studio_preview", look.clone()).await;
    if std::env::var_os("EXPECT_PICTURES").is_none() && seen["ok"] == false {
        assert_eq!(seen["code"], "PREVIEW_UNAVAILABLE");
        println!("There is no renderer, so no picture was checked.");
    } else {
        assert_eq!(seen["focus"], "home/play");
        let play = json!({"id": "play", "rect": [656, 450, 144, 144]});
        assert!(seen["bounds"].as_array().unwrap().contains(&play));
        let first = reply.content[1].as_image().unwrap();
        assert_eq!(first.mime_type, "image/png");
        // The clock is fixed, so the same request always draws the same picture.
        let (again, _) = call("studio_preview", look).await;
        assert!(again.content[1].as_image().unwrap().data == first.data);
    }
    session.cancel().await.unwrap();
}
