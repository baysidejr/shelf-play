use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join(path)).unwrap()).unwrap()
}

#[test]
fn generated_files_are_current() {
    let status = Command::new(env!("CARGO_BIN_EXE_contract-gen"))
        .arg("--check")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn sample_tool_calls_match_the_tool_schemas() {
    let tools = read("schemas/mcp-tools.json");
    let inputs: BTreeMap<_, _> = tools["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            jsonschema::validator_for(&tool["outputSchema"]).unwrap();
            let input = jsonschema::validator_for(&tool["inputSchema"]).unwrap();
            (tool["name"].as_str().unwrap(), input)
        })
        .collect();
    assert_eq!(inputs.len(), 10);
    for (file, document) in [
        (
            "fixtures/mcp/stadia.mcp-calls.json",
            "themes/stadia.theme.json",
        ),
        (
            "fixtures/mcp/story.mcp-calls.json",
            "stories/steel-story.json",
        ),
    ] {
        let calls = read(file);
        for call in calls.as_array().unwrap() {
            let schema = &inputs[call["name"].as_str().unwrap()];
            assert!(schema.is_valid(&call["arguments"]), "{file}: {call}");
        }
        let imported = calls
            .as_array()
            .unwrap()
            .iter()
            .find_map(|call| call.pointer("/arguments/changes/0/document"));
        assert_eq!(imported, Some(&read(document)), "{file}");
    }
}

/// Dependencies point inward: the domain depends on none of the crates around it.
#[test]
fn workspace_crates_depend_only_on_allowed_crates() {
    let allowed = BTreeMap::from([
        ("broker", vec!["contracts", "domain", "library"]),
        ("contract-gen", vec!["contracts", "domain"]),
        ("contracts", vec!["domain"]),
        ("desktop", vec![]),
        ("domain", vec![]),
        ("history-model", vec![]),
        ("installer", vec!["domain", "packaging", "theme-model"]),
        (
            "library",
            vec!["contracts", "domain", "history-model", "packaging"],
        ),
        ("licenses", vec![]),
        ("local-games", vec!["domain"]),
        ("loopback", vec![]),
        (
            "media-core",
            vec![
                "broker",
                "contracts",
                "desktop",
                "domain",
                "history-model",
                "installer",
                "library",
                "local-games",
                "loopback",
                "packaging",
            ],
        ),
        (
            "measure",
            vec![
                "domain",
                "installer",
                "library",
                "loopback",
                "media-core",
                "packaging",
            ],
        ),
        ("packaging", vec!["domain"]),
        (
            "setup",
            vec![
                "broker",
                "contracts",
                "desktop",
                "domain",
                "installer",
                "library",
                "loopback",
                "media-core",
                "packaging",
                "studio-core",
            ],
        ),
        (
            "studio-core",
            vec![
                "contracts",
                "domain",
                "history-model",
                "loopback",
                "packaging",
                "theme-model",
            ],
        ),
        ("store-window", vec![]),
        ("theme-mcp", vec!["studio-core"]),
        ("theme-model", vec![]),
        ("toolchain-check", vec![]),
    ]);
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version=1", "--offline"])
        .current_dir(root())
        .output()
        .unwrap();
    assert!(output.status.success());
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    assert_eq!(packages.len(), allowed.len());
    for package in packages {
        let name = package["name"].as_str().unwrap();
        for dependency in package["dependencies"].as_array().unwrap() {
            let target = dependency["name"].as_str().unwrap();
            if allowed.contains_key(target) {
                assert!(allowed[name].contains(&target), "{name} uses {target}");
            }
            let outside_only = ["serde", "thiserror"];
            assert!(
                name != "domain" || outside_only.contains(&target),
                "domain uses {target}"
            );
        }
    }
}
