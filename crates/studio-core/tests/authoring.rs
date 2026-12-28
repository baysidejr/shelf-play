//! Two programs edit one workspace through the running service.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use loopback::Endpoint;
use serde_json::{Value, json};
use studio_core::client::Client;
use studio_core::server::endpoint_file;
use studio_core::{Caller, Grant, StudioError};

const SERVICE: &str = env!("CARGO_BIN_EXE_studio-core");

fn workspace(name: &str) -> PathBuf {
    let directory =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    directory
}

async fn client(workspace: &Path, name: &str, grants: &[Grant]) -> Client {
    let caller = Caller {
        name: name.into(),
        grants: grants.into(),
    };
    // Nothing stops the service here, so it has to give up by itself soon after the test.
    let mut service = Command::new(SERVICE);
    service.args(["--idle-seconds", "15"]);
    Client::connect(workspace, service, &caller).await.unwrap()
}

fn sample(path: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    serde_json::from_str(&fs::read_to_string(root.join(path)).unwrap()).unwrap()
}

fn stadia_with(edit: impl Fn(&mut Value)) -> Value {
    let mut theme = sample("themes/stadia.theme.json");
    edit(&mut theme);
    theme
}

fn node(theme: &Value, id: &str) -> Value {
    let nodes = theme["screens"][0]["nodes"].as_array().unwrap();
    nodes.iter().find(|node| node["id"] == id).unwrap().clone()
}

fn put(base: u32, operation: &str, node: &Value) -> Value {
    json!({
        "projectId": "stadia", "baseRevision": base, "operationId": operation,
        "changes": [{"op": "put_node", "screenId": "home", "node": node}]
    })
}

async fn start_stadia(client: &Client) {
    let create = json!({"projectId": "stadia", "kind": "theme", "operationId": "create"});
    client.call("studio_create", &create).await.unwrap();
    let theme = stadia_with(|_| {});
    let write = json!({
        "projectId": "stadia", "baseRevision": 0, "operationId": "write",
        "changes": [{"op": "set_document", "document": theme}]
    });
    client.call("studio_apply", &write).await.unwrap();
}

async fn head(client: &Client) -> Value {
    let read = json!({"projectId": "stadia"});
    client.call("studio_read", &read).await.unwrap()
}

fn code(result: Result<Value, StudioError>) -> String {
    result.unwrap_err().code
}

const EDIT: &[Grant] = &[Grant::Read, Grant::Edit];

/// AC-14
#[tokio::test]
async fn two_writers_keep_each_others_work() {
    let directory = workspace("two-writers");
    // Both start the service at once. One of them wins and they share it.
    let (designer, assistant) = tokio::join!(
        client(&directory, "studio", EDIT),
        client(&directory, "assistant", EDIT)
    );
    start_stadia(&designer).await;
    let seen = assistant.changes_after(assistant.latest).await.unwrap();
    assert_eq!(seen.first().unwrap().caller, "studio");

    let theme = head(&assistant).await["document"].clone();
    let mut title = node(&theme, "title");
    title["fontSize"] = 44.into();
    let mut play = node(&theme, "play");
    play["rect"] = json!([656, 450, 144, 144]);

    let waiting = assistant.changes_after(seen.last().unwrap().sequence);
    let (saved, news) = tokio::join!(
        async {
            designer
                .call("studio_apply", &put(1, "title", &title))
                .await
                .unwrap()
        },
        waiting
    );
    assert_eq!(saved["revision"], 2);
    assert_eq!(saved["changedIds"], json!(["home/title"]));
    let news = news.unwrap();
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].revision, 2);

    let conflict = assistant
        .call("studio_apply", &put(1, "play", &play))
        .await
        .unwrap_err();
    assert_eq!(conflict.code, "REVISION_CONFLICT");
    assert_eq!(conflict.current_revision, Some(2));
    assert_eq!(conflict.changed_ids, Some(vec!["home/title".into()]));

    let rebased = put(2, "play", &play);
    let first = assistant.call("studio_apply", &rebased).await.unwrap();
    let retry = assistant.call("studio_apply", &rebased).await.unwrap();
    assert_eq!(first, retry);
    assert_eq!(first["revision"], 3);

    let undo = json!({"projectId": "stadia", "baseRevision": 3, "operationId": "undo", "direction": "undo"});
    let redo = json!({"projectId": "stadia", "baseRevision": 4, "operationId": "redo", "direction": "redo"});
    assert_eq!(
        assistant.call("studio_revert", &undo).await.unwrap()["revision"],
        4
    );
    assert_eq!(
        node(&head(&designer).await["document"], "play")["rect"],
        json!([668, 474, 120, 120])
    );
    assert_eq!(
        assistant.call("studio_revert", &redo).await.unwrap()["revision"],
        5
    );

    let end = head(&designer).await;
    assert_eq!(end["digest"], first["digest"]);
    assert_eq!(node(&end["document"], "title")["fontSize"], 44);
    assert_eq!(
        node(&end["document"], "play")["rect"],
        json!([656, 450, 144, 144])
    );
}

#[tokio::test]
async fn racing_writers_never_share_a_revision() {
    let directory = workspace("race");
    let first = client(&directory, "first", EDIT).await;
    let second = client(&directory, "second", EDIT).await;
    start_stadia(&first).await;
    let theme = head(&first).await["document"].clone();
    for round in 0..20 {
        let mut title = node(&theme, "title");
        title["fontSize"] = (30 + round).into();
        let (a, b) = (
            put(1 + round, &format!("a{round}"), &title),
            put(1 + round, &format!("b{round}"), &title),
        );
        let (a, b) = tokio::join!(
            first.call("studio_apply", &a),
            second.call("studio_apply", &b)
        );
        assert_eq!(u32::from(a.is_ok()) + u32::from(b.is_ok()), 1);
        assert_eq!(code(if a.is_ok() { b } else { a }), "REVISION_CONFLICT");
    }
    assert_eq!(head(&first).await["revision"], 21);
}

/// AC-15
#[tokio::test]
async fn a_bad_change_refuses_the_whole_batch() {
    let directory = workspace("atomic");
    let client = client(&directory, "assistant", EDIT).await;
    start_stadia(&client).await;
    let before = head(&client).await;
    let mut play = node(&before["document"], "play");
    play["rect"] = json!([0, 0, 200, 200]);
    let mut shelf = node(&before["document"], "shelf");
    shelf["bind"] = "script.run".into();
    let mut batch = put(1, "sneaky", &play);
    let changes = batch["changes"].as_array_mut().unwrap();
    changes.push(json!({"op": "put_node", "screenId": "home", "node": shelf}));

    let error = client.call("studio_apply", &batch).await.unwrap_err();
    assert_eq!(error.code, "INVALID_DOCUMENT");
    assert!(
        error.issues[0].path.ends_with("/bind"),
        "{:?}",
        error.issues
    );
    assert_eq!(head(&client).await, before);

    // A refused batch leaves no receipt, so its ID can carry the corrected batch.
    let fixed = client.call("studio_apply", &put(1, "sneaky", &play)).await;
    assert_eq!(fixed.unwrap()["revision"], 2);
}

#[tokio::test]
async fn undo_walks_back_and_a_new_edit_ends_redo() {
    let directory = workspace("undo");
    let client = client(&directory, "studio", EDIT).await;
    start_stadia(&client).await;
    let theme = head(&client).await["document"].clone();
    let size = |size: u32| {
        let mut title = node(&theme, "title");
        title["fontSize"] = size.into();
        title
    };
    let apply = async |base: u32, value: u32| {
        let batch = put(base, &format!("size-{base}"), &size(value));
        client.call("studio_apply", &batch).await.unwrap();
    };
    let revert = async |base: u32, direction: &str| {
        let request = json!({
            "projectId": "stadia", "baseRevision": base,
            "operationId": format!("revert-{base}"), "direction": direction
        });
        client.call("studio_revert", &request).await?;
        let document = head(&client).await["document"].clone();
        Ok::<_, StudioError>(if document.is_null() {
            Value::Null
        } else {
            node(&document, "title")["fontSize"].clone()
        })
    };
    let original = node(&theme, "title")["fontSize"].clone();
    apply(1, 50).await;
    apply(2, 60).await;
    assert_eq!(revert(3, "undo").await.unwrap(), 50);
    assert_eq!(revert(4, "undo").await.unwrap(), original);
    assert_eq!(revert(5, "redo").await.unwrap(), 50);
    assert_eq!(revert(6, "redo").await.unwrap(), 60);
    assert_eq!(revert(7, "redo").await.unwrap_err().code, "NOTHING_TO_REDO");
    assert_eq!(revert(7, "undo").await.unwrap(), 50);
    apply(8, 70).await;
    assert_eq!(revert(9, "redo").await.unwrap_err().code, "NOTHING_TO_REDO");
    assert_eq!(revert(9, "undo").await.unwrap(), 50);
    assert_eq!(revert(10, "undo").await.unwrap(), original);
    assert_eq!(revert(11, "undo").await.unwrap(), Value::Null);
    assert_eq!(
        revert(12, "undo").await.unwrap_err().code,
        "NOTHING_TO_UNDO"
    );
}

#[tokio::test]
async fn refuses_reused_ids_and_missing_grants() {
    let directory = workspace("refusals");
    let editor = client(&directory, "studio", EDIT).await;
    start_stadia(&editor).await;
    let theme = head(&editor).await["document"].clone();

    let reused = put(1, "write", &node(&theme, "play"));
    assert_eq!(
        code(editor.call("studio_apply", &reused).await),
        "KEY_REUSED"
    );
    let again = json!({"projectId": "stadia", "kind": "history", "operationId": "again"});
    assert_eq!(
        code(editor.call("studio_create", &again).await),
        "PROJECT_EXISTS"
    );
    let bad = json!({"projectId": "../etc", "kind": "theme", "operationId": "bad"});
    assert_eq!(
        code(editor.call("studio_create", &bad).await),
        "INVALID_ARGUMENTS"
    );
    let lost = json!({"projectId": "nothing"});
    assert_eq!(
        code(editor.call("studio_read", &lost).await),
        "PROJECT_NOT_FOUND"
    );
    let future = json!({"projectId": "stadia", "revision": 9});
    assert_eq!(
        code(editor.call("studio_read", &future).await),
        "REVISION_NOT_FOUND"
    );
    assert_eq!(code(editor.call("shell", &json!({})).await), "UNKNOWN_TOOL");
    let many = json!({
        "projectId": "stadia", "baseRevision": 1, "operationId": "many",
        "changes": vec![json!({"op": "remove_node", "screenId": "home", "nodeId": "play"}); 65]
    });
    assert_eq!(
        code(editor.call("studio_apply", &many).await),
        "INVALID_ARGUMENTS"
    );
    let huge = json!({"projectId": "x".repeat(1024 * 1024)});
    assert_eq!(code(editor.call("studio_read", &huge).await), "TOO_LARGE");

    let reader = client(&directory, "viewer", &[Grant::Read]).await;
    assert_eq!(head(&reader).await["revision"], 1);
    let edit = put(1, "denied", &node(&theme, "play"));
    assert_eq!(code(reader.call("studio_apply", &edit).await), "FORBIDDEN");
}

#[tokio::test]
async fn a_story_round_trips() {
    let directory = workspace("story");
    let client = client(&directory, "assistant", EDIT).await;
    let mut calls = sample("fixtures/mcp/story.mcp-calls.json");
    for call in calls.as_array_mut().unwrap() {
        let name = call["name"].as_str().unwrap().to_owned();
        if ["studio_create", "studio_apply"].contains(&name.as_str()) {
            client.call(&name, &call["arguments"]).await.unwrap();
        }
    }
    let mut event = sample("stories/steel-story.json")["chapters"][0]["events"][1].clone();
    event["date"] = "2023-02-29".into();
    event["precision"] = "day".into();
    let put = json!({
        "projectId": "steel-story", "baseRevision": 1, "operationId": "leap",
        "changes": [{"op": "put_event", "chapterId": "development", "event": event}]
    });
    let story = client
        .call("studio_read", &json!({"projectId": "steel-story"}))
        .await
        .unwrap();
    let chapter = story["document"]["chapters"][0]["id"].clone();
    let mut put = put;
    put["changes"][0]["chapterId"] = chapter;
    let error = client.call("studio_apply", &put).await.unwrap_err();
    assert_eq!(error.issues[0].path, "/chapters/0/events/1/date");
}

#[tokio::test]
async fn the_connection_refuses_strangers() {
    let directory = workspace("strangers");
    let editor = client(&directory, "studio", EDIT).await;
    let endpoint = Endpoint::read(&endpoint_file(&directory)).unwrap();
    assert!(endpoint.address.ip().is_loopback());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(endpoint_file(&directory))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("http://{}/v1/session", endpoint.address);
    let hello =
        |secret: &str| json!({"secret": secret, "caller": {"name": "x", "grants": ["read"]}});
    let guess = http.post(&url).json(&hello("guess")).send().await.unwrap();
    assert_eq!(guess.status(), 401);
    let good = hello(&endpoint.secret);
    let page = http
        .post(&url)
        .header("Origin", "https://example.com")
        .json(&good);
    assert_eq!(page.send().await.unwrap().status(), 403);
    let rebound = http.post(&url).header("Host", "example.com").json(&good);
    assert_eq!(rebound.send().await.unwrap().status(), 403);
    let tool = format!("http://{}/v1/tools/studio_read", endpoint.address);
    let anonymous = http.post(tool).json(&json!({"projectId": "stadia"}));
    assert_eq!(anonymous.send().await.unwrap().status(), 401);
    editor.close().await.unwrap();
}

#[tokio::test]
async fn work_survives_a_crash() {
    let directory = workspace("crash");
    let mut service = Command::new(SERVICE)
        .arg("--workspace")
        .arg(&directory)
        .spawn()
        .unwrap();
    while Endpoint::read(&endpoint_file(&directory)).is_err() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let before = client(&directory, "studio", EDIT).await;
    start_stadia(&before).await;
    let saved = head(&before).await;
    service.kill().unwrap();
    service.wait().unwrap();
    assert_eq!(
        code(
            before
                .call("studio_read", &json!({"projectId": "stadia"}))
                .await
        ),
        "SERVICE_UNREACHABLE"
    );

    let after = client(&directory, "studio", EDIT).await;
    assert_eq!(head(&after).await, saved);
    let retry = json!({"projectId": "stadia", "kind": "theme", "operationId": "create"});
    assert_eq!(
        after.call("studio_create", &retry).await.unwrap()["revision"],
        0
    );
}

/// The worked example, checked against what `schemas/mcp-tools.json` promises clients.
#[tokio::test]
async fn replies_match_the_published_schemas() {
    let directory = workspace("schemas");
    let client = client(&directory, "assistant", EDIT).await;
    let published = sample("schemas/mcp-tools.json");
    let check = |tool: &str, reply: &Value| {
        let tools = published["tools"].as_array().unwrap();
        let found = tools.iter().find(|entry| entry["name"] == tool).unwrap();
        let schema = jsonschema::validator_for(&found["outputSchema"]).unwrap();
        let errors: Vec<_> = schema.iter_errors(reply).map(|e| e.to_string()).collect();
        assert!(errors.is_empty(), "{tool}: {errors:?}");
    };
    let served = [
        "studio_create",
        "studio_read",
        "studio_apply",
        "studio_diff",
        "studio_validate",
        "studio_revert",
    ];
    let mut last = Value::Null;
    for call in sample("fixtures/mcp/stadia.mcp-calls.json")
        .as_array()
        .unwrap()
    {
        let tool = call["name"].as_str().unwrap();
        if served.contains(&tool) {
            last = client.call(tool, &call["arguments"]).await.unwrap();
            check(tool, &last);
        }
        if tool == "studio_diff" {
            assert_eq!(last["changes"][0]["path"], "home/play/@rect");
        }
    }
    assert_eq!(
        last["revision"],
        sample("fixtures/mcp/expected.json")["headAfterRedo"]
    );

    let play = node(&head(&client).await["document"], "play");
    let stale = client.call("studio_apply", &put(1, "stale", &play)).await;
    let mut reply = json!(stale.unwrap_err());
    reply["ok"] = false.into();
    check("studio_apply", &reply);
}

/// AC-17. Theme exports also run the samples, so `theme-mcp/tests/preview.rs` covers those.
#[tokio::test]
async fn two_workspaces_export_the_same_history() {
    let everything = &[Grant::Read, Grant::Edit, Grant::Export];
    let mut replies = vec![];
    let mut packages = vec![];
    for name in ["export-here", "export-there"] {
        let directory = workspace(name);
        let client = client(&directory, "assistant", everything).await;
        for call in sample("fixtures/mcp/story.mcp-calls.json")
            .as_array()
            .unwrap()
        {
            let tool = call["name"].as_str().unwrap();
            if ["studio_create", "studio_apply", "studio_export"].contains(&tool) {
                let reply = client.call(tool, &call["arguments"]).await.unwrap();
                if tool == "studio_export" {
                    let again = client.call(tool, &call["arguments"]).await.unwrap();
                    assert_eq!(again, reply, "a retry changes nothing");
                    replies.push(reply);
                }
            }
        }
        let read = json!({"projectId": "steel-story"});
        let read = client.call("studio_read", &read).await.unwrap();
        assert_eq!(read["revision"], 1, "an export is not an edit");
        let package = directory.join("packages/steel-story-1.mchistory");
        packages.push(fs::read(package).unwrap());

        let reuse = json!({
            "projectId": "steel-story", "revision": 0, "operationId": "pack-story"
        });
        assert_eq!(
            code(client.call("studio_export", &reuse).await),
            "KEY_REUSED"
        );
        let blank = json!({"projectId": "steel-story", "revision": 0, "operationId": "blank"});
        let refused = client.call("studio_export", &blank).await.unwrap_err();
        assert_eq!(refused.code, "PACKAGE_INVALID");
        assert_eq!(refused.issues.len(), 1);
    }
    assert!(packages[0] == packages[1]);
    assert_eq!(replies[0], replies[1]);
    // If only one system disagrees, something about that system got in. A change to the story, the
    // manifest or the exporter version changes this for all of them.
    assert_eq!(
        replies[0]["packageDigest"],
        "106ff1d0e3e41dd03cf2e22db566f7a33b45690b620f3d2369f4cbd741ef0299"
    );
}

#[tokio::test]
async fn validation_reports_what_blocks_an_export() {
    let directory = workspace("validate");
    fs::create_dir_all(directory.join("assets")).unwrap();
    for name in ["shelf-art.png", "Not An ID.png", "script.sh"] {
        fs::write(directory.join("assets").join(name), "bytes").unwrap();
    }
    let client = client(&directory, "assistant", EDIT).await;
    let assets = client.assets().await.unwrap();
    assert_eq!(assets.len(), 1);
    assert_eq!(
        (assets[0].asset_id.as_str(), assets[0].bytes),
        ("shelf-art", 5)
    );

    let validate = async |revision: u32| {
        let request = json!({"projectId": "stadia", "revision": revision, "fixture": "mixed"});
        client.call("studio_validate", &request).await.unwrap()
    };
    start_stadia(&client).await;
    assert_eq!(validate(0).await["valid"], false);
    assert_eq!(validate(1).await["valid"], true);

    let mut art = node(&head(&client).await["document"], "art");
    art.as_object_mut().unwrap().remove("bind");
    for (base, id, valid) in [(1, "shelf-art", true), (2, "lost-art", false)] {
        art["assetId"] = id.into();
        client
            .call("studio_apply", &put(base, id, &art))
            .await
            .unwrap();
        assert_eq!(validate(base + 1).await["valid"], valid, "{id}");
    }
    assert_eq!(
        validate(3).await["issues"][0]["path"],
        "/screens/0/nodes/1/assetId"
    );
}
