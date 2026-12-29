# Part of tools/check-package.sh, which has `room` and `fail`.

mount="$room/image"
hdiutil attach dist/media-center-macos.dmg -mountpoint "$mount" -nobrowse -readonly -quiet
[[ -L "$mount/Applications" ]] || fail "The image doesn't show where the app goes"
# Dragging it there does the same.
app="$room/Applications/Media Center.app"
mkdir -p "$room/Applications"
ditto "$mount/Media Center.app" "$app"
studio="$room/Applications/Theme Studio.app"
ditto "$mount/Theme Studio.app" "$studio"
hdiutil detach "$mount" -quiet
for one in "$app" "$studio"; do
  codesign --verify --deep --strict --verbose=2 "$one"
  plutil -lint "$one/Contents/Info.plist"
  icon="$(plutil -extract CFBundleIconFile raw "$one/Contents/Info.plist")"
  [[ -s "$one/Contents/Resources/$icon.icns" ]] || fail "$one has no icon"
done
for program in "$app"/Contents/MacOS/* "$studio"/Contents/MacOS/*; do
  lipo "$program" -verify_arch arm64 x86_64 || fail "$program is not for all Macs"
done
for name in godot.txt rust.txt rust-standard-library.html; do
  [[ -s "$app/Contents/Resources/licenses/$name" ]] || fail "The licenses in $name are missing"
done

echo "The window of the stores is there"
result=0
"$app/Contents/MacOS/store-window" 2>/dev/null || result=$?
[[ $result == 2 ]] || fail "It ended with $result instead of explaining how to use it"

echo "The TV app starts its own service, on a screen"
"$app/Contents/MacOS/media-center" -- --data="$room/library" >"$room/tv.log" 2>&1 &
tv=$!
for _ in {1..300}; do
  [[ -f "$room/library/core.endpoint.json" ]] && break
  sleep 0.1
done
[[ -f "$room/library/core.endpoint.json" ]] || { cat "$room/tv.log"; fail "The service did not start"; }
sleep 10
cat "$room/tv.log"
if [[ -n "${PICTURE:-}" ]]; then
  screencapture -x "$PICTURE" || echo "This Mac takes no pictures of its screen"
fi
kill -0 "$tv" || fail "The TV app closed"
! grep -q "SCRIPT ERROR\|could not start" "$room/tv.log" || fail "The TV app has a problem"
pkill -f "$app/Contents/MacOS" || true
wait "$tv" || true

echo "Theme Studio opens from its own app"
# macOS learns about apps in the usual folder by itself, and not in this one.
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app"
open "$studio"
for _ in {1..300}; do
  pgrep -f "MacOS/media-center .*--studio" >/dev/null && break
  sleep 0.1
done
sleep 10
if [[ -n "${PICTURE:-}" ]]; then
  screencapture -x "$PICTURE" || echo "This Mac takes no pictures of its screen"
fi
pgrep -f "MacOS/media-center .*--studio" >/dev/null || fail "Theme Studio did not open"
pkill -f "$app/Contents/MacOS" || true

echo "Theme Studio's tools work without the repository"
THEME_MCP="$app/Contents/MacOS/theme-mcp" cargo test --release --locked -p theme-mcp --test preview -- --ignored
