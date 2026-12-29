#!/bin/sh
# Makes the helper that keeps the key (see key.c) in the folder given. This was done ONCE. The result is
# in this folder, signed, and goes into every version unchanged. A new one could not read what the old
# one saved, so this script is here to show how it was made, not to be run again.
set -eu
to=${1:?the folder for the result}
name=io.github.ntbnaren7.abrakeydabra.key
helper="$to/$name.xpc"
[ ! -e "$helper" ] || { echo "$helper exists"; exit 1; }
mkdir -p "$helper/Contents/MacOS"
clang -Os -Wall -Wextra -Werror -arch arm64 -arch x86_64 -mmacosx-version-min=13.0 -framework Security -framework CoreFoundation \
    "$(dirname "$0")/key.c" -o "$helper/Contents/MacOS/key"
cat > "$helper/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$name</string>
  <key>CFBundleName</key><string>Abrakeydabra</string>
  <key>CFBundleExecutable</key><string>key</string>
  <key>CFBundlePackageType</key><string>XPC!</string>
  <key>CFBundleShortVersionString</key><string>1</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>XPCService</key>
  <dict>
    <key>ServiceType</key><string>Application</string>
    <key>JoinExistingSession</key><true/>
  </dict>
</dict></plist>
PLIST
echo "built $helper; it still needs the signature"
