#!/bin/sh
# Builds "Mr.3D.app" for macOS.
#
# The bundle is what makes the program double-clickable: without it, macOS has no
# window title, no icon and no Dock identity to show.
set -eu

cd "$(dirname "$0")/.."
ROOT="$(pwd)"
APP="$ROOT/dist/Mr.3D.app"
BIN_NAME="mr3d"

# Error messages in the program name source files; without this they would carry
# the home folder of whoever built it.
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$ROOT=mr3d"

echo "==> Release-Build"
cargo build --release -p gb-app

# Ask cargo where the output actually goes: this checkout redirects target/ to a
# local disk because the project lives on a network share.
TARGET_DIR=$(cargo metadata --format-version 1 --no-deps \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')

echo "==> Icon rendern"
python3 "$ROOT/dist/make_icon.py" "$ROOT/dist/icon.png" >/dev/null
ICONSET="$ROOT/dist/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"
for size in 16 32 64 128 256 512; do
    sips -z "$size" "$size" "$ROOT/dist/icon.png" \
        --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
done
# The @2x variants are what Retina displays actually pick up.
for size in 16 32 256 512; do
    double=$((size * 2))
    sips -z "$double" "$double" "$ROOT/dist/icon.png" \
        --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$ROOT/dist/AppIcon.icns"

echo "==> Bundle bauen"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET_DIR/release/$BIN_NAME" "$APP/Contents/MacOS/$BIN_NAME"
cp "$ROOT/dist/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"

# Debug entries also point into the home folder; the function names stay.
strip -S "$APP/Contents/MacOS/$BIN_NAME"

echo "==> Lizenzen sammeln"
python3 "$ROOT/dist/third_party_licenses.py" "$APP/Contents/Resources/Licenses"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Mr.3D</string>
    <key>CFBundleDisplayName</key>
    <string>Mr.3D</string>
    <key>CFBundleIdentifier</key>
    <string>dev.mr3d.app</string>
    <key>CFBundleVersion</key>
    <string>0.1.0</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleExecutable</key>
    <string>mr3d</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
PLIST

# Ad hoc, without a developer certificate: enough for macOS to accept the bundle
# as undamaged, but a downloaded copy still has to be allowed by hand.
echo "==> Signieren"
xattr -cr "$APP"
codesign --force --sign - "$APP"

echo "==> Prüfen"
codesign --verify --strict "$APP"
plutil -lint "$APP/Contents/Info.plist"
test -x "$APP/Contents/MacOS/$BIN_NAME"
echo "Fertig: $APP"
