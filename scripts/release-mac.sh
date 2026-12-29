#!/bin/sh
# Builds the download for Macs: dist/Abrakeydabra-<version>-mac.dmg, for Apple silicon and Intel.
#
# It is signed with the project's own certificate, which costs nothing. macOS does not trust that, so the
# warning on the first start stays. But it sees that a new version comes from the same maker, and the
# Accessibility permission survives an update.
#
# The pairing survives too, because of the helper in mac/key. It goes in as it is, never built or signed
# again: see mac/key/key.c.
#
# The secret key is in a keychain of its own on the Mac that makes the releases, and never in this
# repository. Without that keychain, use bundle-mac.sh.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
certificate=5528A94342C614502AC414885D24C0C2D50005CC
keychain="$HOME/Library/Keychains/abrakeydabra-signing.keychain-db"
login="$HOME/Library/Keychains/login.keychain-db"
app=dist/Abrakeydabra.app
helper=io.github.ntbnaren7.abrakeydabra.key.xpc
[ -e "$keychain" ] || { echo "the certificate is not on this Mac; use scripts/bundle-mac.sh"; exit 1; }
[ "$(security list-keychains -d user | wc -l | tr -d ' ')" = 1 ] || { echo "this Mac has more keychains than expected"; exit 1; }

# Your own folders do not belong in a program that others download.
export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo/registry/src=crates --remap-path-prefix=$PWD=abrakeydabra --remap-path-prefix=$HOME=home"
sh scripts/bundle-mac.sh
cargo build --release --locked -p abrakeydabra --bin abrakeydabra --target aarch64-apple-darwin --target x86_64-apple-darwin
lipo -create target/*-apple-darwin/release/abrakeydabra -output "$app/Contents/MacOS/abrakeydabra"

mkdir "$app/Contents/XPCServices"
ditto "mac/key/$helper" "$app/Contents/XPCServices/$helper"

# codesign only looks in the list of keychains, so ours joins it for this moment.
trap 'security list-keychains -d user -s "$login"; security lock-keychain "$keychain"' EXIT
password=$(security find-generic-password -s "Abrakeydabra signing" -a keychain -w "$login")
printf 'unlock-keychain -p %s "%s"\n' "$password" "$keychain" | security -i > /dev/null
security list-keychains -d user -s "$login" "$keychain"
codesign --force --options runtime --timestamp=none --sign "$certificate" "$app"
codesign --verify --deep --strict "$app"
# The keychain knows the helper by these two numbers, one for each kind of Mac.
for kind in arm64:8d128e3c420ea2272e08a62f4f5d69c49af22a83 x86_64:1f11343573c242425ac992f5367c1d6601872e86; do
    codesign -dvvv --arch "${kind%:*}" "$app/Contents/XPCServices/$helper" 2>&1 | grep -q "^CDHash=${kind#*:}$" ||
        { echo "the helper is not the one of the earlier versions; everyone would have to connect again"; exit 1; }
done

rm -rf dist/dmg
mkdir dist/dmg
ditto "$app" dist/dmg/Abrakeydabra.app
ln -s /Applications dist/dmg/Applications
# The guide for the warning on the first start: see mac/window.
mkdir dist/dmg/.background
cp mac/window/window.tiff dist/dmg/.background/
cp mac/window/arrangement dist/dmg/.DS_Store
hdiutil create -quiet -ov -volname Abrakeydabra -srcfolder dist/dmg -format UDZO "dist/Abrakeydabra-$version-mac.dmg"
rm -rf dist/dmg
shasum -a 256 "dist/Abrakeydabra-$version-mac.dmg"
