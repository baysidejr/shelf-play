#!/usr/bin/env bash
# Builds and opens the TV app on this computer's library.
# The library lives in the folder named by the first argument, or in .library in this checkout.
set -euo pipefail
cd "$(dirname "$0")/.."

data="${1:-$PWD/.library}"
mkdir -p "$data"
cargo build --release --locked -p media-core
godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --path godot -- --data="$data"
