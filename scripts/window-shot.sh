#!/bin/bash
# Photographs only Sail's window, not the rest of the screen, for checking
# how it looks: `scripts/window-shot.sh out.png [pid]`.
#
# Without a pid it takes the Sail run from this folder in development
# (`./target/debug/sail`), else the installed app. The window is found among
# the process's windows as the first ordinary one that is not a menu bar
# strip (33 or 30 points high) nor WebKit's hidden 500×500 window.

set -euo pipefail
cd "$(dirname "$0")/.."

OUT="${1:?usage: scripts/window-shot.sh out.png [pid]}"
PID="${2:-$(pgrep -f '^./target/debug/sail' | head -1 || true)}"
PID="${PID:-$(pgrep -f '/Applications/Sail.app/Contents/MacOS/sail' | head -1 || true)}"
[ -n "$PID" ] || { echo "Sail is not running" >&2; exit 1; }

WINDOW=$(swift - "$PID" <<'EOF'
import CoreGraphics
let pid = Int32(CommandLine.arguments[1])!
let windows = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as! [[String: Any]]
for window in windows where (window[kCGWindowOwnerPID as String] as? Int32) == pid
    && (window[kCGWindowLayer as String] as? Int) == 0 {
    let bounds = window[kCGWindowBounds as String] as! [String: Any]
    let height = bounds["Height"] as! Double, width = bounds["Width"] as! Double
    if height > 40 && !(width == 500 && height == 500) {
        print(window[kCGWindowNumber as String]!)
        break
    }
}
EOF
)
[ -n "$WINDOW" ] || { echo "no Sail window found" >&2; exit 1; }
screencapture -x -o -l "$WINDOW" "$OUT"
echo "$OUT"
