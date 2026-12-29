#!/bin/sh
# Installs the latest Abrakeydabra on a Mac, or updates it:
#
#   curl -fsSL https://abrakeydabra.vercel.app/install | sh
#
# macOS stops apps that a browser downloaded until you allow them in System Settings. What curl downloads
# does not get that mark, so this skips that step. In its place, the script checks that the app carries the
# certificate of this project, and stops if not.
set -eu

fail() { echo "$1" >&2; exit 1; }

# All in one function, so that nothing runs if only half of this file arrives.
main() {
    releases=https://github.com/ntbnaren7/abrakeydabra/releases
    ours='=identifier "io.github.ntbnaren7.abrakeydabra" and certificate leaf = H"5528a94342c614502ac414885d24c0c2d50005cc"'
    [ "$(uname)" = Darwin ] || fail "This is for Macs. For Windows: $releases/latest"
    [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || fail "Abrakeydabra needs macOS 13 or later."

    folder=/Applications
    [ -w "$folder" ] || folder="$HOME/Applications"
    mkdir -p "$folder"
    app="$folder/Abrakeydabra.app"

    latest=$(curl -fsS --proto =https -o /dev/null -w '%{redirect_url}' "$releases/latest") || fail "Could not reach GitHub."
    version=${latest##*/v}
    case "$version" in '' | *[!0-9.]*) fail "GitHub gave an unexpected answer. Try again later." ;; esac

    # Right after a release, GitHub can still name the one before it.
    have=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist" 2>/dev/null) || have=0
    newest=$(printf '%s\n' "$have" "$version" | sort -t. -k1,1n -k2,2n -k3,3n | tail -n 1)
    [ "$newest" = "$version" ] || fail "You have Abrakeydabra $have, and GitHub names $version as the latest. Nothing was changed."

    work=$(mktemp -d)
    next=$(mktemp -d "$folder/.Abrakeydabra-install-XXXXXX")
    trap 'hdiutil detach -quiet -force "$work/disk" 2>/dev/null || true; rm -rf "$work" "$next"' EXIT
    echo "Downloading Abrakeydabra $version"
    curl -fL --proto =https --progress-bar -o "$work/new.dmg" "$releases/download/v$version/Abrakeydabra-$version-mac.dmg" ||
        fail "The download did not work."
    mkdir "$work/disk"
    hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$work/disk" "$work/new.dmg" || fail "The download is damaged."
    ditto "$work/disk/Abrakeydabra.app" "$next/Abrakeydabra.app"
    codesign --verify --deep --strict -R "$ours" "$next/Abrakeydabra.app" 2>/dev/null ||
        fail "The download is not signed by this project. Nothing was installed."

    # The old version makes room only now, when the new one is known to be good.
    if [ -e "$app" ]; then
        pkill -U "$(id -u)" -f "^$app/Contents/MacOS/abrakeydabra" && sleep 1
        mv "$app" "$next/old.app"
    fi
    mv "$next/Abrakeydabra.app" "$app" || {
        [ ! -e "$next/old.app" ] || mv "$next/old.app" "$app"
        fail "The new version could not be put in $folder."
    }
    open "$app"
    echo "Done. Abrakeydabra is in your menu bar. Click it to go on."
}

main
