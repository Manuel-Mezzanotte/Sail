#!/bin/bash
# Sail for macOS: installs or updates to the latest version, and opens it.
#
#   curl -fsSL https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install-macos.sh | bash
#
# - Downloads Sail-macos.zip from the latest release (with SAIL_ZIP it uses
#   a zip already on the disk instead, for the trials).
# - Asks the installed Sail to quit if it is open, only that one, so it
#   saves its tabs first.
# - Puts it in /Applications/Sail.app (SAIL_APP for another place). Each
#   file is written next to the old one and renamed over it: nothing is
#   deleted, and the data stay where they are.
# - Opens it (not with SAIL_NO_OPEN=1, for the trials).
#
# Running the same command again updates to the latest version.
#
# Everything is inside main, called on the last line: with `curl | bash`
# the shell has read the whole script before it starts.

main() {
    set -euo pipefail

    local release="https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/Sail-macos.zip"
    local app="${SAIL_APP:-/Applications/Sail.app}"
    local id="com.manuelmezzanotte.sail"

    # 1. A Mac that can run it: Apple Silicon and macOS 13 or later.
    [[ "$(uname -s)" == "Darwin" ]] || fail "questo comando è per macOS. Su Windows, in PowerShell: irm https://github.com/Manuel-Mezzanotte/Sail/releases/latest/download/install.ps1 | iex"
    [[ "$(uname -m)" == "arm64" ]] || fail "Sail per macOS è solo per i Mac con Apple Silicon (M1 e successivi)."
    local major
    major=$(sw_vers -productVersion | cut -d. -f1)
    (( major >= 13 )) || fail "serve macOS 13 Ventura o successivo (questo Mac ha $(sw_vers -productVersion))."

    # 2. The package: downloaded, or the one given for the trials.
    local work zip new
    work=$(mktemp -d)
    zip="${SAIL_ZIP:-}"
    if [[ -z "$zip" ]]; then
        zip="$work/Sail-macos.zip"
        echo "Scarico Sail..."
        curl -fL --progress-bar -o "$zip" "$release" </dev/null
    fi
    ditto -x -k "$zip" "$work"
    new="$work/Sail.app"
    [[ -x "$new/Contents/MacOS/sail" ]] || fail "lo zip non contiene Sail.app."

    # 3. The installed Sail, if it is open: asked to quit, so it saves its
    #    tabs. The other Sails (the trials, another folder) are left alone.
    running() { pgrep -f "^$app/Contents/MacOS/sail" >/dev/null 2>&1; }
    if running; then
        echo "Chiudo Sail..."
        osascript -e "tell application id \"$id\" to quit" </dev/null >/dev/null 2>&1 || true
        local tick
        for tick in $(seq 1 40); do running || break; sleep 0.25; done
        if running; then fail "Sail è ancora aperta: chiudila e rilancia il comando."; fi
    fi

    # 4. The app, in its place, one file at a time.
    local file
    mkdir -p "$app"
    while read -r file; do
        mkdir -p "$(dirname "$app/$file")"
        cp "$new/$file" "$app/$file.new"
        mv -f "$app/$file.new" "$app/$file"
    done < <(cd "$new" && find . -type f)
    xattr -dr com.apple.quarantine "$app" 2>/dev/null || true

    local version build
    version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
    build=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$app/Contents/Info.plist")
    echo "Sail $version ($build) installata in $app."

    # 5. Sail, known to Launchpad and Spotlight, and opened.
    if [[ "${SAIL_NO_OPEN:-}" != "1" ]]; then
        touch "$app"
        /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$app" </dev/null || true
        echo "Per farne il browser predefinito: Impostazioni di Sail > Generale."
        open "$app" </dev/null
    fi
}

fail() {
    echo "Sail: $1" >&2
    exit 1
}

main "$@"
