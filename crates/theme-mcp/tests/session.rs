//! Full sessions with the real programs, over the same pipes that an AI client uses.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rmcp::ServiceExt;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, ErrorCode,
    GetPromptRequestParams, Implementation, ProtocolVersion, ReadResourceRequestParams,
};
use rmcp::service::{ClientLifecycleMode, ClientServiceExt, RunningService, ServiceError};
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, model::ResourceContents};
use serde_json::{Value, json};
use tokio::process::Command;

type Session = RunningService<RoleClient, ClientConfig>;

fn sample(path: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    serde_json::from_str(&fs::read_to_string(root.join(path)).unwrap()).unwrap()
}

fn workspace(name: &str) -> PathBuf {
    let directory =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn bridge(workspace: &Path, grant: &str) -> TokioChildProcess {
    let mut command = Command::new(env!("CARGO_BIN_EXE_theme-mcp"));
    command
        .arg("--workspace")
        .arg(workspace)
        .args(["--grant", grant]);
    // These tests run before Godot is installed. `preview.rs` uses the real one.
    command.env("STUDIO_GODOT", "no-such-program");
    TokioChildProcess::new(command).unwrap()
}

fn tester() -> ClientConfig {
    ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("tester", "1"),
    )
}

async fn connect(workspace: &Path, grant: &str) -> Session {
    let lifecycle = ClientLifecycleMode::Discover {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
    };
    let bridge = bridge(workspace, grant);
    tester()
        .serve_with_lifecycle(bridge, lifecycle)
        .await
        .unwrap()
}

async fn call(session: &Session, tool: &str, arguments: Value) -> CallToolResult {
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object")
    };
    let request = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);
    session.call_tool(request).await.unwrap()
}

fn content(result: &CallToolResult) -> &Value {
    result.structured_content.as_ref().unwrap()
}

/// The kit's worked example, by a client that may not export. `preview.rs` exports with Godot.
#[tokio::test]
async fn a_client_can_write_and_correct_a_theme() {
    let directory = workspace("theme");
    let session = connect(&directory, "edit").await;
    let tools = session.list_all_tools().await.unwrap();
    let mut last = Value::Null;
    for step in sample("fixtures/mcp/stadia.mcp-calls.json")
        .as_array()
        .unwrap()
    {
        let name = step["name"].as_str().unwrap();
        let tool = tools.iter().find(|tool| tool.name == name).unwrap();
        let result = call(&session, name, step["arguments"].clone()).await;
        if ["studio_preview", "studio_simulate"].contains(&name) {
            assert_eq!(content(&result)["code"], "PREVIEW_UNAVAILABLE");
            continue;
        }
        if name == "studio_export" {
            assert_eq!(content(&result)["code"], "FORBIDDEN");
            continue;
        }
        assert_ne!(result.is_error, Some(true), "{result:?}");
        last = content(&result).clone();
        let schema = json!(tool.output_schema.as_ref().unwrap());
        let schema = jsonschema::validator_for(&schema).unwrap();
        assert!(schema.is_valid(&last), "{name}: {last}");
        // Clients without structured results read the same thing as text.
        let text = &result.content[0].as_text().unwrap().text;
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), last);
    }
    assert_eq!(last["revision"], 4);

    let mut read = call(&session, "studio_read", json!({"projectId": "stadia"})).await;
    let document = read.structured_content.take().unwrap()["document"].clone();
    let play = &document["screens"][0]["nodes"][3];
    let expected = sample("fixtures/mcp/expected.json");
    assert_eq!(play["rect"], expected["playRectAfterEdit"]);
    session.cancel().await.unwrap();
}

#[tokio::test]
async fn refusals_are_structured_and_say_what_to_do() {
    let directory = workspace("refusals");
    let session = connect(&directory, "edit").await;
    let create = json!({"projectId": "mine", "kind": "theme", "operationId": "create"});
    call(&session, "studio_create", create).await;

    let mut theme = sample("themes/column.theme.json");
    theme["screens"][0]["nodes"][0]["rect"] = json!([1900, 0, 100, 100]);
    let batch = json!({
        "projectId": "mine", "baseRevision": 0, "operationId": "first",
        "changes": [{"op": "set_document", "document": theme}]
    });
    let result = call(&session, "studio_apply", batch.clone()).await;
    assert_eq!(result.is_error, Some(true));
    let error = content(&result);
    assert_eq!(
        (&error["ok"], &error["code"]),
        (&json!(false), &json!("INVALID_DOCUMENT"))
    );
    assert_eq!(error["issues"][0]["path"], "/screens/0/nodes/0/rect");
    let message = error["issues"][0]["message"].as_str().unwrap();
    assert!(message.starts_with("OUT_OF_BOUNDS"), "{message}");

    let explained = call(&session, "studio_describe", json!({"topic": "errors"})).await;
    let explained = &content(&explained)["data"];
    assert!(explained["errors"]["INVALID_DOCUMENT"].is_string());
    assert!(explained["issues"]["OUT_OF_BOUNDS"].is_string());

    // Something that isn't a tool is a protocol error, not a result.
    for name in ["studio_install", "shell"] {
        let request = CallToolRequestParams::new(name);
        let Err(ServiceError::McpError(error)) = session.call_tool(request).await else {
            panic!("{name} was accepted")
        };
        assert_eq!(error.code, ErrorCode::INVALID_PARAMS);
    }

    let reader = connect(&directory, "read").await;
    let result = call(&reader, "studio_apply", batch).await;
    assert_eq!(content(&result)["code"], "FORBIDDEN");
    let read = call(&reader, "studio_read", json!({"projectId": "mine"})).await;
    assert_eq!(content(&read)["revision"], 0);
    session.cancel().await.unwrap();
    reader.cancel().await.unwrap();
}

#[tokio::test]
async fn resources_and_prompts_teach_the_format() {
    let directory = workspace("reference");
    fs::create_dir_all(directory.join("assets")).unwrap();
    fs::write(directory.join("assets/box-art.png"), "bytes").unwrap();
    let session = connect(&directory, "read").await;
    for resource in session.list_all_resources().await.unwrap() {
        let request = ReadResourceRequestParams::new(resource.uri.clone());
        let read = session.read_resource(request).await.unwrap();
        let ResourceContents::TextResourceContents { text, .. } = &read.contents[0] else {
            panic!("{} is not text", resource.uri)
        };
        if resource.name == "start" {
            assert!(text.starts_with("# "));
            continue;
        }
        let topic = call(&session, "studio_describe", json!({"topic": resource.name})).await;
        assert_eq!(
            serde_json::from_str::<Value>(text).unwrap(),
            content(&topic)["data"]
        );
    }
    let assets = call(&session, "studio_describe", json!({"topic": "assets"})).await;
    assert_eq!(content(&assets)["data"]["assets"][0]["assetId"], "box-art");

    let lost = ReadResourceRequestParams::new("file:///etc/passwd");
    assert!(session.read_resource(lost).await.is_err());

    assert_eq!(session.list_all_prompts().await.unwrap().len(), 3);
    let request = GetPromptRequestParams::new("repair_navigation");
    assert!(session.get_prompt(request.clone()).await.is_err());
    let arguments = json!({"projectId": "mine"}).as_object().unwrap().clone();
    let prompt = session
        .get_prompt(request.with_arguments(arguments))
        .await
        .unwrap();
    assert!(json!(prompt).to_string().contains("mine"));
    session.cancel().await.unwrap();
}

/// Many clients still open with the older handshake.
#[tokio::test]
async fn older_clients_can_negotiate() {
    let directory = workspace("older");
    let session = tester().serve(bridge(&directory, "read")).await.unwrap();
    let agreed = &session.peer_info().unwrap().protocol_version;
    assert_eq!(*agreed, ProtocolVersion::LATEST_WITH_INITIALIZE);
    let start = call(&session, "studio_describe", json!({"topic": "start"})).await;
    assert!(content(&start)["data"]["guide"].is_string());
    session.cancel().await.unwrap();
}

#[tokio::test]
async fn a_stopped_service_starts_again() {
    let directory = workspace("restart");
    let endpoint = directory.join("studio.endpoint.json");
    let service = Path::new(env!("CARGO_BIN_EXE_theme-mcp"))
        .with_file_name(format!("studio-core{}", std::env::consts::EXE_SUFFIX));
    let mut service = Command::new(service)
        .arg("--workspace")
        .arg(&directory)
        .spawn()
        .unwrap();
    while !endpoint.exists() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let session = connect(&directory, "edit").await;
    let create = json!({"projectId": "mine", "kind": "theme", "operationId": "create"});
    let first = call(&session, "studio_create", create.clone()).await;
    assert_eq!(first.is_error, Some(false));
    service.kill().await.unwrap();
    let again = call(&session, "studio_create", create).await;
    assert_eq!(content(&first), content(&again));
    session.cancel().await.unwrap();
}
