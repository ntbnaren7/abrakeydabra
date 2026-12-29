#!/bin/sh
# Draws window.tiff from window.html, and arranges the window of the Mac download (see arrange.py).
# Only needed after a change of the design. The results are in this folder, for release-mac.sh.
# Needs Chrome, and Python with ds_store and mac_alias:   PYTHON=... mac/window/draw.sh
set -eu
cd "$(dirname "$0")"
chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
work=$(mktemp -d)
disk=/Volumes/Abrakeydabra
[ ! -e "$disk" ] || { echo "close the disk image $disk first"; exit 1; }
trap 'hdiutil detach -quiet "$disk" 2>/dev/null; rm -rf "$work"' EXIT
for size in 1 2; do # for normal and for sharp screens, in one file
    "$chrome" --headless --disable-gpu --hide-scrollbars --user-data-dir="$work/chrome" --window-size=660,470 \
        --force-device-scale-factor=$size --screenshot="$work/$size.png" "file://$PWD/window.html" 2>/dev/null
done
sips -s dpiWidth 144 -s dpiHeight 144 "$work/2.png" >/dev/null
tiffutil -cathidpicheck "$work/1.png" "$work/2.png" -out window.tiff 2>/dev/null

# The Finder finds the picture by the name of the volume, so the arrangement fits every version. For
# this it must be opened in the usual place.
mkdir -p "$work/files/.background"
cp window.tiff "$work/files/.background/"
hdiutil create -quiet -volname Abrakeydabra -srcfolder "$work/files" -format UDRW "$work/try.dmg"
hdiutil attach -quiet -nobrowse "$work/try.dmg"
"${PYTHON:-python3}" arrange.py "$disk" "$work/arrangement"
cp "$work/arrangement" arrangement
ls -l window.tiff arrangement
