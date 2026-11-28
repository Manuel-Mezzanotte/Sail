#!/bin/bash
# Sail on Windows, worked on from the Mac: the Windows 11 virtual machine
# (ssh host "sailvm", docs/PIANO-WINDOWS.md) gets a copy of the working tree
# in C:\src\Sail and builds it there.
#
#   scripts/windows/vm.sh sync                 copy the tree (tracked and new files)
#   scripts/windows/vm.sh cargo build -p sail  copy, then run the command in C:\src\Sail
#   scripts/windows/vm.sh --no-sync <command>  run without copying
#
# The copy keeps each file's time, so cargo rebuilds only what changed, and
# files gone from the Mac are taken away in the copy too (target stays).
set -euo pipefail

HOST="${SAIL_VM:-sailvm}"
root="$(cd "$(dirname "$0")/../.." && pwd)"

sync() {
    local archive
    archive="$(mktemp -t sail-src)"
    (
        cd "$root"
        git ls-files -co --exclude-standard > .vm-files
        { cat .vm-files; echo .vm-files; } | tr '\n' '\0' |
            COPYFILE_DISABLE=1 tar --null -T - -czf "$archive"
        rm -f .vm-files
    )
    scp -q -o BatchMode=yes "$archive" "$HOST:C:/src/sail-src.tgz"
    rm -f "$archive"
    ssh -o BatchMode=yes "$HOST" \
        'New-Item -ItemType Directory -Force -Path C:\src\Sail | Out-Null; tar -xzf C:\src\sail-src.tgz -C C:\src\Sail; if ($LASTEXITCODE -ne 0) { exit 1 }; powershell -NoProfile -ExecutionPolicy Bypass -File C:\src\Sail\scripts\windows\vm-sync.ps1'
}

if [[ "${1:-}" == "sync" ]]; then
    sync
    exit 0
fi

if [[ "${1:-}" == "--no-sync" ]]; then
    shift
else
    sync
fi

[[ $# -gt 0 ]] || { echo "usage: $0 sync | [--no-sync] <command>" >&2; exit 2; }
ssh -o BatchMode=yes "$HOST" "Set-Location C:\\src\\Sail; $*; exit \$LASTEXITCODE"
