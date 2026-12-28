#!/usr/bin/env bash
# Builds and opens the TV app on this computer's library. On Windows, run this from Git Bash.
# The library lives in the folder named by the first argument, or in .library in this checkout.
set -euo pipefail
cd "$(dirname "$0")/.."

data="${1:-$PWD/.library}"
mkdir -p "$data"
command -v cygpath >/dev/null && data="$(cygpath --mixed --absolute "$data")"
# Windows cannot replace a program that is still running.
cargo build --release --locked -p media-core ||
  echo "Close the running media-core and run this again to update it." >&2
godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --path godot -- --data="$data"
