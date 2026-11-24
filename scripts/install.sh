#!/bin/bash
# Builds Sail in release mode and installs it as /Applications/Sail.app.
#
# Run it again after every change: it rebuilds and replaces the program
# inside the app. Nothing is ever deleted; each file is written next to the
# old one and then renamed over it, so a running Sail keeps working until
# it is reopened.
#
#   scripts/install.sh            # to /Applications
#   SAIL_APP=~/Desktop/Sail.app scripts/install.sh

set -euo pipefail
cd "$(dirname "$0")/.."

APP="${SAIL_APP:-/Applications/Sail.app}"
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
BUILD=$(git rev-list --count HEAD 2>/dev/null || echo 1)

cargo build --release -p sail

mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

replace() {
    cp "$1" "$2.new"
    mv -f "$2.new" "$2"
}

replace target/release/sail "$APP/Contents/MacOS/sail"
replace assets/brand/Sail.icns "$APP/Contents/Resources/Sail.icns"
sed -e "s/__VERSION__/$VERSION/" -e "s/__BUILD__/$BUILD/" assets/Info.plist > "$APP/Contents/Info.plist.new"
mv -f "$APP/Contents/Info.plist.new" "$APP/Contents/Info.plist"

# With «Sail Local» (scripts/make-signing-identity.sh) the signature stays
# the same from one install to the next, and macOS keeps the permissions
# given to Sail; without it, a local signature, enough for this Mac.
if security find-identity -v -p codesigning 2>/dev/null | grep -q '"Sail Local"'; then
    codesign --force --sign "Sail Local" "$APP"
else
    codesign --force --sign - "$APP"
fi

# Tells Launchpad, Spotlight and the Dock about the app and its icon.
touch "$APP"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$APP"

echo "Sail $VERSION ($BUILD) installata in $APP"
