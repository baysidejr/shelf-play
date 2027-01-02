#!/usr/bin/env bash
# Runs every check that CI runs. With `--release` it tests the programs as they are built for a package.
# On Windows, run this from Git Bash. It only checks Theme Studio there, because Media Center is for Linux.
set -euo pipefail
cd "$(dirname "$0")/.."
profile=dev
if [[ "${1:-}" == --release ]]; then
  profile=release
fi

if [[ "$(uname -s)" != Linux ]]; then
  studio=(-p studio-core -p theme-mcp -p theme-model -p history-model -p packaging -p loopback)
  cargo clippy "${studio[@]}" --all-targets --locked -- --deny warnings
  cargo test --profile "$profile" "${studio[@]}" --locked
  godot="$(tools/install-godot.sh)"
  "$godot" --headless --path godot --import
  "$godot" --headless --path godot --script res://tests/run_studio.gd
  "$godot" --headless --path godot --script res://tests/run_stories.gd
  cargo test --profile "$profile" --locked -p theme-mcp --test preview -- --ignored
  exit
fi

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- --deny warnings
cargo test --profile "$profile" --workspace --locked
quick=tags::tests::a_hundred_taps_start_a_hundred_films_quickly
cargo test --profile "$profile" --locked -p media-core --lib -- --ignored --exact --nocapture "$quick"

godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --headless --path godot --script res://tests/run_contracts.gd
"$godot" --headless --path godot --script res://tests/run_views.gd
"$godot" --headless --path godot --script res://tests/run_routes.gd
"$godot" --headless --path godot --script res://tests/run_studio.gd
"$godot" --headless --path godot --script res://tests/run_stories.gd
GODOT="$godot" cargo test --profile "$profile" --locked -p media-core --test tv -- --ignored

# This window needs a screen, too.
shop=(cargo test --profile "$profile" --locked -p store-window --test window -- --ignored)
# Pictures need a renderer, and the runners have a virtual display.
contrast=("$godot" --path godot --script res://tests/run_contrast.gd)
preview=(cargo test --profile "$profile" --locked -p theme-mcp --test preview -- --ignored)
if [[ -z "${DISPLAY:-}" ]] && command -v xvfb-run >/dev/null; then
  xvfb-run --auto-servernum "${contrast[@]}"
  EXPECT_PICTURES=1 xvfb-run --auto-servernum "${preview[@]}"
  xvfb-run --auto-servernum "${shop[@]}"
  windows=screen::tests::the_home_button_goes_to_media_center_and_back
  xvfb-run --auto-servernum cargo test --profile "$profile" --locked -p desktop --lib -- --ignored --exact "$windows"
else
  "${preview[@]}"
  "${shop[@]}"
fi
