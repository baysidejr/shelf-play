#!/usr/bin/env bash
# Builds and opens Theme Studio. On Windows, run this from Git Bash.
set -euo pipefail
cd "$(dirname "$0")/.."

# Windows cannot replace a running program. The service stops ten seconds after Studio and every
# AI client have closed.
cargo build --release --locked -p studio-core
cargo build --release --locked -p theme-mcp ||
  echo "Close your AI client and run this again to update its connector." >&2
godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --path godot res://addons/theme_studio/studio.tscn "$@"
