#!/usr/bin/env bash
# Builds and opens Theme Studio.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release --locked -p studio-core -p theme-mcp
godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --path godot res://addons/theme_studio/studio.tscn "$@"
