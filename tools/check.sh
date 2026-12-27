#!/usr/bin/env bash
# Runs every check that CI runs. On Windows, run this from Git Bash.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- --deny warnings
cargo test --workspace --locked

godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --headless --path godot --script res://tests/run_contracts.gd
"$godot" --headless --path godot --script res://tests/run_views.gd
"$godot" --headless --path godot --script res://tests/run_studio.gd
