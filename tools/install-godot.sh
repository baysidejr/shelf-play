#!/usr/bin/env bash
# Downloads the pinned Godot editor into .tools/ and prints the path of its executable.
set -euo pipefail

version=4.8-stable
[[ "$(uname -s)-$(uname -m)" == Linux-x86_64 ]] || {
  echo "No pinned Godot build for $(uname -s) $(uname -m)" >&2
  exit 1
}
asset="Godot_v${version}_linux.x86_64.zip"
sha512=3b56f9fe8f0ea24c9af9ed820d6f7897664aef4aa0fba5fa8cfc2ed6022782bba1a7a1ca69b940e680b0e942b3e154c651db1609c9eb9c96f31f2fad8352193b
executable="Godot_v${version}_linux.x86_64"

directory="$(cd "$(dirname "$0")/.." && pwd)/.tools/godot-${version}"
if [[ ! -f "$directory/$executable" ]]; then
  mkdir -p "$directory"
  archive="$directory/$asset"
  curl --fail --silent --show-error --location --retry 3 --output "$archive" \
    "https://github.com/godotengine/godot/releases/download/${version}/${asset}"
  actual="$(sha512sum <"$archive")"
  if [[ "${actual%% *}" != "$sha512" ]]; then
    rm "$archive"
    echo "$asset does not match its pinned checksum" >&2
    exit 1
  fi
  unzip -q -o "$archive" -d "$directory"
  rm "$archive"
fi
echo "$directory/$executable"
