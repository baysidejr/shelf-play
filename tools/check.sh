#!/usr/bin/env bash
# Runs every check that CI runs. On Windows, run this from Git Bash. With `--release` it tests the programs
# as they are built for a package.
set -euo pipefail
cd "$(dirname "$0")/.."
profile=dev
if [[ "${1:-}" == --release ]]; then
  profile=release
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
# Pictures need a renderer. The Linux runners have a virtual display, and Windows has none to rely on.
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
  # macOS asks a person first whether a program may move the pointer.
  [[ "$(uname -s)" == Darwin ]] || "${shop[@]}"
fi
