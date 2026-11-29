#!/bin/bash
# Sail for the Macs with Apple Silicon: the release build, packed as
# dist/Sail-macos.zip, for scripts/install-macos.sh to download.
#
#   scripts/release-macos.sh
#
# The app is put together in a temporary folder, not in the project: an app
# left in the project would be one more Sail for Spotlight and Launch
# Services, next to the one in /Applications.

set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
BUILD=$(git rev-list --count HEAD 2>/dev/null || echo 1)

cargo build --release -p sail

STAGE=$(mktemp -d)
APP="$STAGE/Sail.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" dist

cp target/release/sail "$APP/Contents/MacOS/sail"
cp assets/brand/Sail.icns "$APP/Contents/Resources/Sail.icns"
sed -e "s/__VERSION__/$VERSION/" -e "s/__BUILD__/$BUILD/" assets/Info.plist > "$APP/Contents/Info.plist"

# The same signature as scripts/install.sh: «Sail Local» when this Mac has
# it, a local one otherwise. Downloaded with curl the app is not put in
# quarantine, so either is enough for it to open on another Mac.
if security find-identity -v -p codesigning 2>/dev/null | grep -q '"Sail Local"'; then
    codesign --force --sign "Sail Local" "$APP"
else
    codesign --force --sign - "$APP"
fi

ZIP=dist/Sail-macos.zip
ditto -c -k --norsrc --noextattr --noqtn --keepParent "$APP" "$ZIP.new"
mv -f "$ZIP.new" "$ZIP"
printf '%s' "$VERSION" > dist/version.txt

SIZE=$(du -h "$ZIP" | cut -f1 | tr -d ' ')
echo "Sail $VERSION ($BUILD) per macOS: $ZIP ($SIZE)"
