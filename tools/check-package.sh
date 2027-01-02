#!/usr/bin/env bash
# Installs the folder that tools/package.sh made, uses it and removes it again.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
  echo "$1" >&2
  exit 1
}

room="$(mktemp -d)"
trap 'rm -rf "$room" || true' EXIT
export HOME="$room/home" XDG_DATA_HOME="$room/share" XDG_CONFIG_HOME="$room/config"
mkdir -p "$room/library"
printf '[{"name": "films", "path": "%s", "contents": "movies"}]' "$room/films" >"$room/library/roots.json"
mkdir -p "$room/films"
printf '\x1A\x45\xDF\xA3' >"$room/films/Harbor Lights.mkv"

# A copy without this repository around it.
mkdir "$room/unpacked"
tar -xzf dist/media-center-linux.tar.gz -C "$room/unpacked" --strip-components=1
for name in godot.txt rust.txt rust-standard-library.html; do
  [[ -s "$room/unpacked/licenses/$name" ]] || fail "The licenses in $name are missing"
done
setup=("$room/unpacked/media-center-setup" --programs "$room/programs" --data "$room/library")
"${setup[@]}"
installed=("$room"/programs/versions/*/)
installed="${installed[0]%/}"
for name in media-center theme-studio; do
  grep -qrx "Icon=$installed/icons/$name.png" "$XDG_DATA_HOME/applications" || fail "$name has no icon in the menu"
done

echo "The window of the stores is there, and finds everything that it is made of"
result=0
"$installed/store-window" 2>/dev/null || result=$?
[[ $result == 2 ]] || fail "It ended with $result instead of explaining how to use it"

echo "The TV app starts its own service, and shows the film"
# A service that was cut off leaves its address behind.
printf '{"address": "127.0.0.1:9", "secret": "gone"}' >"$room/library/core.endpoint.json"
"$installed/media-center" --headless -- --data="$room/library" >"$room/tv.log" 2>&1 &
has_service() {
  # The old file can be gone a moment before the new one is there.
  local address
  address="$(cat "$room/library/core.endpoint.json" 2>/dev/null)" || return 1
  [[ "$address" == *'"address"'* && "$address" != *'"gone"'* ]]
}
for _ in {1..600}; do
  has_service && break
  sleep 0.1
done
has_service || { cat "$room/tv.log"; fail "The service did not start"; }
sleep 3
if grep -q "SCRIPT ERROR\|could not start" "$room/tv.log"; then
  cat "$room/tv.log"
  fail "The TV app has a problem"
fi

if [[ -n "${EXPECT_PICTURES:-}" ]]; then
  echo "The measuring program gets through all of its steps"
  # Without a graphics card it misses some targets, and then it ends with an error.
  "$room/unpacked/media-center-measure" --quick --report "$room/measurements.md" || true
  grep --quiet "in the background" "$room/measurements.md" || fail "There is no complete report"
fi

echo "Removing it closes both, and keeps the library"
"${setup[@]}" --at-sign-in
"${setup[@]}" --remove
for _ in {1..100}; do
  jobs -r | grep -q . || break
  sleep 0.1
done
! jobs -r | grep -q . || { cat "$room/tv.log"; fail "The TV app is still open"; }
[[ -f "$room/library/library.db" ]] || fail "The library is gone"

echo "Theme Studio's tools work without the repository"
THEME_MCP="$room/unpacked/theme-mcp" cargo test --release --locked -p theme-mcp --test preview -- --ignored
