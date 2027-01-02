#!/usr/bin/env bash
# Builds what the Media Center system is made of, in dist/: an archive, and next to it the folder that is in it. That
# folder runs without this repository or any tools.
set -euo pipefail
cd "$(dirname "$0")/.."

# The same version as tools/install-godot.sh and godot/export_presets.cfg.
version=4.8-stable
sha512=1a9f118018565249d83751c9278940b08c1c00bf5c02951a55741a122cefed497fe7178832ec3818b3887f7adab03b0e4f07b0526080325292d2a08679f7e307
[[ "$(uname -s)-$(uname -m)" == Linux-x86_64 ]] || {
  echo "Media Center is for Linux on x86-64, and this is $(uname -s) $(uname -m)" >&2
  exit 1
}
player=linux_release.x86_64

# The file that runs a finished Godot project. It only comes in one download for all systems.
templates=".tools/templates-$version"
if [[ ! -f "$templates/$player" ]]; then
  mkdir -p "$templates"
  archive="$templates/templates.zip"
  curl --fail --silent --show-error --location --retry 3 --output "$archive" \
    "https://github.com/godotengine/godot/releases/download/${version}/Godot_v${version}_export_templates.tpz"
  actual="$(sha512sum <"$archive")"
  if [[ "${actual%% *}" != "$sha512" ]]; then
    rm "$archive"
    echo "The export templates do not match their pinned checksum" >&2
    exit 1
  fi
  unzip -q -o -j "$archive" "templates/$player" -d "$templates"
  rm "$archive"
fi

# The version's name, which is also the name of its folder.
MEDIA_CENTER_BUILD="$(git rev-parse --short=10 HEAD)"
[[ -z "$(git status --porcelain)" ]] || MEDIA_CENTER_BUILD+="-$(date +%Y%m%d%H%M%S)"
export MEDIA_CENTER_BUILD
release="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
name="media-center-$release-linux"
folder="dist/$name"
rm -rf "$folder"

mkdir -p "$folder/docs" "$folder/licenses"
cargo build --release --locked -p media-core -p store-window -p studio-core -p theme-mcp -p setup -p measure
for program in media-core store-window studio-core theme-mcp media-center-setup media-center-measure; do
  cp "target/release/$program" "$folder/"
done

godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
"$godot" --headless --path godot --export-pack pack "$PWD/$folder/media-center.pck"
mkdir "$folder/icons"
cp tools/installers/icons/*.png "$folder/icons/"
cp "$templates/$player" "$folder/media-center"
chmod +x "$folder/media-center"
cp -R themes fixtures stories "$folder/"
rm -r "$folder/fixtures/conformance" "$folder/fixtures/mcp"
cp LICENSE "$folder/"
cp docs/using.md docs/build-home.md "$folder/docs/"
# What the programs contain, with its licenses.
"$godot" --headless --path godot --script res://tools/licenses.gd -- "$PWD/$folder/licenses/godot.txt"
cp godot/addons/media_ui/fonts/*.OFL.txt "$folder/licenses/"
cargo run --release --locked -p licenses -- "$folder/licenses/rust.txt"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$folder/licenses/rust-standard-library.html"

# The name of this file stays the same, because websites link to it.
tar -C dist -czf dist/media-center-linux.tar.gz "$name"
echo "$folder"
