#!/usr/bin/env bash
# Builds and opens Theme Studio. On Windows, run this from Git Bash.
set -euo pipefail
cd "$(dirname "$0")/.."

# Windows cannot replace a running program. The service stops ten seconds after Studio closes.
cargo build --release --locked -p studio-core
godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --path godot res://addons/theme_studio/studio.tscn "$@"
