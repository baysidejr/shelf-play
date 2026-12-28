#!/usr/bin/env bash
# Builds a folder that runs without this repository or any tools, and a zip file of it, in dist/.
# On Windows, run this from Git Bash.
set -euo pipefail
cd "$(dirname "$0")/.."

# The same version as tools/install-godot.sh.
version=4.8-stable
sha512=1a9f118018565249d83751c9278940b08c1c00bf5c02951a55741a122cefed497fe7178832ec3818b3887f7adab03b0e4f07b0526080325292d2a08679f7e307
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) system=linux player=linux_release.x86_64 exe= ;;
  MINGW*-x86_64 | MSYS*-x86_64) system=windows player=windows_release_x86_64.exe exe=.exe ;;
  *)
    echo "There is no package for $(uname -s) $(uname -m) yet" >&2
    exit 1
    ;;
esac

# The file that runs a finished Godot project. It only comes in one download for all systems.
templates=".tools/templates-$version"
if [[ ! -f "$templates/$player" ]]; then
  mkdir -p "$templates"
  archive="$templates/templates.zip"
  curl --fail --silent --show-error --location --retry 3 --output "$archive" \
    "https://github.com/godotengine/godot/releases/download/${version}/Godot_v${version}_export_templates.tpz"
  if [[ "$(sha512sum <"$archive")" != "$sha512 "* ]]; then
    rm "$archive"
    echo "The export templates do not match their pinned checksum" >&2
    exit 1
  fi
  if command -v unzip >/dev/null; then
    unzip -q -o -j "$archive" "templates/$player" -d "$templates"
  else
    "$(cygpath --sysdir)/tar.exe" -xf "$archive" -C "$templates" --strip-components=1 "templates/$player"
  fi
  rm "$archive"
fi

# The version's name, which is also the name of its folder.
MEDIA_CENTER_BUILD="$(git rev-parse --short=10 HEAD)"
[[ -z "$(git status --porcelain)" ]] || MEDIA_CENTER_BUILD+="-$(date +%Y%m%d%H%M%S)"
export MEDIA_CENTER_BUILD
programs=(media-core store-window studio-core theme-mcp media-center-setup media-center-measure)
cargo build --release --locked -p media-core -p store-window -p studio-core -p theme-mcp -p setup -p measure
godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import

release="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
name="media-center-$release-$system"
folder="dist/$name"
rm -rf "$folder" "$folder.zip"
mkdir -p "$folder/docs"
"$godot" --headless --path godot --export-pack pack "$PWD/$folder/media-center.pck"
cp "$templates/$player" "$folder/media-center$exe"
chmod +x "$folder/media-center$exe"
for program in "${programs[@]}"; do
  cp "target/release/$program$exe" "$folder/"
done
cp -R themes fixtures stories "$folder/"
rm -r "$folder/fixtures/conformance" "$folder/fixtures/mcp"
cp LICENSE "$folder/"
cp docs/using.md docs/build-home.md "$folder/docs/"
# What the programs contain, with its licenses.
mkdir "$folder/licenses"
"$godot" --headless --path godot --script res://tools/licenses.gd -- "$PWD/$folder/licenses/godot.txt"
cp godot/addons/media_ui/fonts/*.OFL.txt "$folder/licenses/"
cargo run --release --locked -p licenses -- "$folder/licenses/rust.txt"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$folder/licenses/rust-standard-library.html"

if command -v zip >/dev/null; then
  (cd dist && zip -q -r "$name.zip" "$name")
else
  (cd dist && "$(cygpath --sysdir)/tar.exe" -a -cf "$name.zip" "$name")
fi
echo "$folder"
