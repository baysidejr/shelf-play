#!/usr/bin/env bash
# Downloads the pinned Godot editor into .tools/ and prints the path of its executable.
# On Windows, run this from Git Bash.
set -euo pipefail

version=4.8-stable
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    asset="Godot_v${version}_linux.x86_64.zip"
    sha512=3b56f9fe8f0ea24c9af9ed820d6f7897664aef4aa0fba5fa8cfc2ed6022782bba1a7a1ca69b940e680b0e942b3e154c651db1609c9eb9c96f31f2fad8352193b
    executable="Godot_v${version}_linux.x86_64"
    ;;
  Darwin-arm64)
    asset="Godot_v${version}_macos.arm64.zip"
    sha512=3df1db4f3b3ecfaf9d759166e3129881a3cf88e3c2ad9190cbd6d7831c42826aa13aa468e71d83c27368c6fabd0f5689b6902ce3ce350e60a04ac081ae8991b5
    executable="Godot.app/Contents/MacOS/Godot"
    ;;
  MINGW*-x86_64 | MSYS*-x86_64)
    asset="Godot_v${version}_win64.exe.zip"
    sha512=77434f7784af1cdec189904028a8ba1fe491c101d95eed480f9fe09d960eb33c06bd1115b03f5ad70a644315973b869296eb1cc9b8be45940b0acce4a0dd9b7a
    executable="Godot_v${version}_win64_console.exe"
    ;;
  *)
    echo "No pinned Godot build for $(uname -s) $(uname -m)" >&2
    exit 1
    ;;
esac

directory="$(cd "$(dirname "$0")/.." && pwd)/.tools/godot-${version}"
if [[ ! -f "$directory/$executable" ]]; then
  mkdir -p "$directory"
  archive="$directory/$asset"
  curl --fail --silent --show-error --location --retry 3 --output "$archive" \
    "https://github.com/godotengine/godot/releases/download/${version}/${asset}"
  if command -v sha512sum >/dev/null; then
    actual="$(sha512sum <"$archive")"
  else
    actual="$(shasum -a 512 <"$archive")"
  fi
  if [[ "${actual%% *}" != "$sha512" ]]; then
    rm "$archive"
    echo "$asset does not match its pinned checksum" >&2
    exit 1
  fi
  if command -v unzip >/dev/null; then
    unzip -q -o "$archive" -d "$directory"
  else
    # Git Bash has no unzip, but the tar that comes with Windows can read zip files.
    "$(cygpath --sysdir)/tar.exe" -xf "$archive" -C "$directory"
  fi
  rm "$archive"
fi
echo "$directory/$executable"
