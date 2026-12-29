#!/usr/bin/env bash
# Builds what people download, in dist/: an installer for Windows, an archive for Linux and a disk image for
# macOS. The folder next to it runs without this repository or any tools.
# On Windows, run this from Git Bash. Without Inno Setup it only builds the folder there.
set -euo pipefail
cd "$(dirname "$0")/.."

# The same version as tools/install-godot.sh and godot/export_presets.cfg.
version=4.8-stable
sha512=1a9f118018565249d83751c9278940b08c1c00bf5c02951a55741a122cefed497fe7178832ec3818b3887f7adab03b0e4f07b0526080325292d2a08679f7e307
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) system=linux player=linux_release.x86_64 exe= ;;
  MINGW*-x86_64 | MSYS*-x86_64) system=windows player=windows_release_x86_64.exe exe=.exe ;;
  Darwin-arm64) system=macos player=macos.zip exe= ;;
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
  if command -v sha512sum >/dev/null; then
    actual="$(sha512sum <"$archive")"
  else
    actual="$(shasum -a 512 <"$archive")"
  fi
  if [[ "${actual%% *}" != "$sha512" ]]; then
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
release="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# What a release calls itself, such as 0.1.12.
shown="${MEDIA_CENTER_RELEASE:-$release}"
name="media-center-$release-$system"
folder="dist/$name"
rm -rf "$folder"

programs=(media-core store-window studio-core theme-mcp)
if [[ $system == macos ]]; then
  # An app from the Applications folder needs no program that installs it.
  app="$folder/Media Center.app"
  bin="$app/Contents/MacOS"
  files="$app/Contents/Resources"
else
  programs+=(media-center-setup media-center-measure)
  bin="$folder"
  files="$folder"
fi
mkdir -p "$bin" "$files/docs" "$files/licenses"

packages=(-p media-core -p store-window -p studio-core -p theme-mcp -p setup -p measure)
if [[ $system == macos ]]; then
  # One app for Macs with Apple's and with Intel's processors.
  export MACOSX_DEPLOYMENT_TARGET=11.0
  targets=(aarch64-apple-darwin x86_64-apple-darwin)
  rustup target add "${targets[@]}"
  cargo build --release --locked "${packages[@]}" "${targets[@]/#/--target=}"
  for program in "${programs[@]}"; do
    lipo -create "target/${targets[0]}/release/$program" "target/${targets[1]}/release/$program" \
      -output "$bin/$program"
  done
else
  cargo build --release --locked "${packages[@]}"
  for program in "${programs[@]}"; do
    cp "target/release/$program$exe" "$bin/"
  done
fi

godot="$(tools/install-godot.sh)"
"$godot" --headless --path godot --import
if [[ $system == windows ]]; then
  # Also gives the program its icon. The preset names the file that runs it.
  "$godot" --headless --path godot --export-release windows "$(cygpath --mixed --absolute "$bin/media-center.exe")"
  [[ -f "$bin/media-center.exe" && -f "$files/media-center.pck" ]] || exit 1
else
  "$godot" --headless --path godot --export-pack pack "$PWD/$files/media-center.pck"
fi
icons=tools/installers/icons
if [[ $system == macos ]]; then
  unzip -q -o -j "$templates/$player" "macos_template.app/Contents/MacOS/godot_macos_release.*" -d "$templates"
  lipo -create "$templates"/godot_macos_release.{arm64,x86_64} -output "$bin/media-center"
  sed "s/@VERSION@/$shown/" tools/installers/Info.plist >"$app/Contents/Info.plist"
  cp "$icons/media-center.icns" "$files/"
  # An app for its own place in the Applications folder. It only asks the other one to open Theme Studio.
  studio="$folder/Theme Studio.app"
  mkdir -p "$studio/Contents/MacOS" "$studio/Contents/Resources"
  sed "s/@VERSION@/$shown/" tools/installers/theme-studio.plist >"$studio/Contents/Info.plist"
  cp "$icons/theme-studio.icns" "$studio/Contents/Resources/"
  clang -Os -Wall -Werror -arch arm64 -arch x86_64 tools/installers/theme-studio.c \
    -o "$studio/Contents/MacOS/theme-studio"
else
  mkdir "$files/icons"
  if [[ $system == windows ]]; then
    cp "$icons"/*.ico "$files/icons/"
  else
    cp "$icons"/*.png "$files/icons/"
    cp "$templates/$player" "$bin/media-center"
  fi
fi
chmod +x "$bin/media-center$exe"
cp -R themes fixtures stories "$files/"
rm -r "$files/fixtures/conformance" "$files/fixtures/mcp"
cp LICENSE "$files/"
cp docs/using.md docs/build-home.md "$files/docs/"
# What the programs contain, with its licenses.
"$godot" --headless --path godot --script res://tools/licenses.gd -- "$PWD/$files/licenses/godot.txt"
cp godot/addons/media_ui/fonts/*.OFL.txt "$files/licenses/"
cargo run --release --locked -p licenses -- "$files/licenses/rust.txt"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$files/licenses/rust-standard-library.html"

# The names of these files stay the same, because websites link to them.
case $system in
  linux) tar -C dist -czf dist/media-center-linux.tar.gz "$name" ;;
  windows)
    compiler="$(command -v ISCC.exe || true)"
    [[ -n "$compiler" ]] || compiler="/c/Program Files (x86)/Inno Setup 6/ISCC.exe"
    if [[ -f "$compiler" ]]; then
      # Git Bash would take the options for paths.
      MSYS2_ARG_CONV_EXCL='*' "$compiler" /Qp "/DVersion=$shown" \
        "/DFolder=$(cygpath --windows --absolute "$folder")" "/DOutput=$(cygpath --windows --absolute dist)" \
        "$(cygpath --windows --absolute tools/installers/windows.iss)"
    else
      echo "Without Inno Setup 6 there is no installer, only the folder" >&2
    fi
    ;;
  macos)
    # Macs with Apple's processors start nothing without a signature. This one names nobody, so macOS still asks
    # the owner about the app the first time.
    codesign --force --deep --sign - "$app"
    codesign --force --sign - "$studio"
    ln -s /Applications "$folder/Applications"
    # The virus scanner of macOS sometimes holds the image for a moment.
    for try in 1 2 3; do
      hdiutil create -volname "Media Center" -srcfolder "$folder" -format UDZO -ov dist/media-center-macos.dmg && break
      [[ $try != 3 ]] || exit 1
      sleep 5
    done
    ;;
esac
echo "$folder"
