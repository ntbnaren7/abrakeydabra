#!/bin/sh
# Builds dist/Abrakeydabra.app (or in the folder given). macOS needs a bundle, not a bare program, for a
# menu bar app: the bundle is what gets the permissions and the login item.
set -eu
cd "$(dirname "$0")/.."
target=${CARGO_TARGET_DIR:-target}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=${1:-dist}/Abrakeydabra.app

cargo build --release -p abrakeydabra --target-dir "$target"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/release/abrakeydabra" "$app/Contents/MacOS/"
cp assets/abra.icns "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>io.github.ntbnaren7.abrakeydabra</string>
  <key>CFBundleName</key><string>Abrakeydabra</string>
  <key>CFBundleExecutable</key><string>abrakeydabra</string>
  <key>CFBundleIconFile</key><string>abra</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key>
  <string>Abrakeydabra sends your keyboard and pointer to your other computer over your network.</string>
</dict></plist>
PLIST
# "-" is a signature without an identity. macOS then ties the Accessibility
# permission and the keychain entry to this exact build, so after a rebuild the
# permission must be granted again and the computers paired again.
# Set SIGN_ID to a certificate of your own to keep the permission, or to a Developer ID to keep both.
# The downloads keep both with a helper that answers only them: see mac/key/key.c.
codesign --force --options runtime --sign "${SIGN_ID:--}" "$app"
echo "built $app"
