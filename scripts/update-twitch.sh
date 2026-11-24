#!/bin/sh
# Fetches the latest TwitchAdSolutions "vaft" script and its licence into
# crates/webkit/src/third_party/. Read the diff before committing it.
set -eu

cd "$(dirname "$0")/.."
dir=crates/webkit/src/third_party
base=https://raw.githubusercontent.com/pixeltris/TwitchAdSolutions/master
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

curl -fsSL --max-time 60 "$base/vaft/vaft.user.js" -o "$work/vaft.user.js"
curl -fsSL --max-time 60 "$base/LICENSE" -o "$work/LICENSE"

# A userscript, not an error page.
grep -q '==UserScript==' "$work/vaft.user.js"
grep -q 'MIT License' "$work/LICENSE"

cp "$work/vaft.user.js" "$dir/twitch-vaft.js"
cp "$work/LICENSE" "$dir/twitch-vaft-LICENSE"

echo "vaft $(sed -n 's|^// @version *||p' "$dir/twitch-vaft.js")"
shasum -a 256 "$dir/twitch-vaft.js"
echo "Update the version, commit and SHA-256 in $dir/README.md, then: git diff $dir"
