#!/bin/bash
# Sail on Windows, worked on from the Mac: the Windows 11 virtual machine
# (ssh host "sailvm", docs/PIANO-WINDOWS.md) gets a copy of the working tree
# in C:\src\Sail and builds it there.
#
#   scripts/windows/vm.sh sync                 copy the tree (tracked and new files)
#   scripts/windows/vm.sh cargo build -p sail  copy, then run the command in C:\src\Sail
#   scripts/windows/vm.sh --no-sync <command>  run without copying
#
# A trial run on the virtual machine's desktop (SSH has no desktop of its
# own, so scheduled tasks start what must show there; data in
# C:\src\prova\dati, never the real ones):
#
#   scripts/windows/vm.sh try-setup            the tasks, the trial scripts and the trial
#                                              extension (prova/estensione), once
#   scripts/windows/vm.sh try [address]        stop the trial Sail, start it again
#   scripts/windows/vm.sh do <command>...      a debug command (debug-commands)
#   scripts/windows/vm.sh again [arguments]    start the trial Sail a second time, with these
#                                              arguments: the one open should get them
#   scripts/windows/vm.sh input "click 900 600" "rightclick 900 600" "key ctrl+t" "type ciao" "wait 500"
#   scripts/windows/vm.sh shot <file.png>      a picture of the desktop, to the Mac
#   scripts/windows/vm.sh windows              Sail's windows, where they are
#   scripts/windows/vm.sh log [lines]          the end of the trial's log
#   scripts/windows/vm.sh stop                 stop the trial Sail
#   scripts/windows/vm.sh release              the release for the PCs (x64), packed in the VM,
#                                              copied to dist/ on the Mac
#   scripts/windows/vm.sh serve                the trial pages on http://localhost:8123/
#                                              (prova/pagine, and a slow download)
#
# The copy keeps each file's time, so cargo rebuilds only what changed, and
# files gone from the Mac are taken away in the copy too (target stays).
# The trial scripts never take the foreground (conhost --headless), which
# would close Sail's overlays; the clicks run with high privileges, or
# Windows drops them when an administrator's window is in front.
set -euo pipefail

HOST="${SAIL_VM:-sailvm}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
remote() { ssh -o BatchMode=yes "$HOST" "$@" | tr -d '\r'; }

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
    remote 'New-Item -ItemType Directory -Force -Path C:\src\Sail | Out-Null; tar -xzf C:\src\sail-src.tgz -C C:\src\Sail; if ($LASTEXITCODE -ne 0) { exit 1 }; powershell -NoProfile -ExecutionPolicy Bypass -File C:\src\Sail\scripts\windows\vm-sync.ps1'
}

# Stops only the trial's own Sail (the one built in C:\src\Sail).
stop_trial='Get-Process sail -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq "C:\src\Sail\target\debug\sail.exe" } | Stop-Process; Start-Sleep -Milliseconds 500'

case "${1:-}" in
sync)
    sync
    exit 0
    ;;
try-setup)
    sync
    remote 'New-Item -ItemType Directory -Force C:\src\prova\dati, C:\src\prova\pagine, C:\src\prova\dati\extensions\prova-sail | Out-Null
Copy-Item C:\src\Sail\scripts\windows\prova\* C:\src\prova\ -Recurse -Force
Copy-Item C:\src\Sail\scripts\windows\prova\estensione\* C:\src\prova\dati\extensions\prova-sail\ -Force
$quiet = "conhost.exe --headless powershell -NoProfile -ExecutionPolicy Bypass"
schtasks /Create /TN SailProva /TR "C:\src\prova\avvia.cmd" /SC ONCE /ST 23:59 /IT /F | Out-Null
schtasks /Create /TN SailFoto /TR "$quiet -File C:\src\prova\foto.ps1" /SC ONCE /ST 23:59 /IT /F | Out-Null
schtasks /Create /TN SailFinestre /TR "$quiet -Command & C:\src\prova\finestre.ps1 > C:\src\prova\finestre.txt" /SC ONCE /ST 23:59 /IT /F | Out-Null
schtasks /Create /TN SailInput /TR "$quiet -File C:\src\prova\input.ps1" /SC ONCE /ST 23:59 /IT /RL HIGHEST /F | Out-Null
schtasks /Create /TN SailServer /TR "$quiet -File C:\src\prova\server.ps1" /SC ONCE /ST 23:59 /IT /RL HIGHEST /F | Out-Null
schtasks /Create /TN SailAncora /TR "C:\src\prova\ancora.cmd" /SC ONCE /ST 23:59 /IT /F | Out-Null
"pronto"'
    exit 0
    ;;
try)
    address="${2:-https://example.com}"
    remote "$stop_trial
\$dll = Get-ChildItem C:\src\Sail\target\debug\build -Recurse -Filter WebView2Loader.dll | Where-Object { \$_.FullName -like '*\arm64\*' } | Select-Object -First 1
if (\$dll) { Copy-Item \$dll.FullName C:\src\Sail\target\debug\ -Force }
[IO.File]::WriteAllText('C:\src\prova\indirizzo.txt', '$address')
schtasks /Run /TN SailProva | Out-Null; Start-Sleep 12; Get-Content C:\src\prova\sail.log -Tail 5"
    exit 0
    ;;
again)
    shift
    remote "[IO.File]::WriteAllText('C:\src\prova\ancora.txt', '$*'); Remove-Item C:\src\prova\ancora.log -ErrorAction SilentlyContinue; schtasks /Run /TN SailAncora | Out-Null; Start-Sleep 4; if (Test-Path C:\src\prova\ancora.log) { Get-Content C:\src\prova\ancora.log -Tail 3 }; Get-Content C:\src\prova\sail.log -Tail 4"
    exit 0
    ;;
do)
    shift
    remote "[IO.File]::WriteAllText('C:\src\prova\dati\debug-commands', '$*' + [char]10); Start-Sleep 3; Get-Content C:\src\prova\sail.log -Tail 6"
    exit 0
    ;;
input)
    shift
    lines="$(printf '%s`n' "$@")"
    remote "[IO.File]::WriteAllText('C:\src\prova\input.txt', \"$lines\"); schtasks /Run /TN SailInput | Out-Null; Start-Sleep 4"
    exit 0
    ;;
shot)
    out="${2:?file}"
    remote 'Remove-Item C:\src\prova\schermo.png -ErrorAction SilentlyContinue; schtasks /Run /TN SailFoto | Out-Null; Start-Sleep 5'
    scp -q -o BatchMode=yes "$HOST:C:/src/prova/schermo.png" "$out"
    exit 0
    ;;
windows)
    remote 'schtasks /Run /TN SailFinestre | Out-Null; Start-Sleep 4; Get-Content C:\src\prova\finestre.txt'
    exit 0
    ;;
log)
    remote "Get-Content C:\src\prova\sail.log -Tail ${2:-20}"
    exit 0
    ;;
stop)
    remote "$stop_trial; 'fermata'"
    exit 0
    ;;
release)
    sync
    # PowerShell 5.1 counts cargo's progress on stderr as errors: what
    # matters is the zip, which scp below fails without.
    remote 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\src\Sail\scripts\windows\release.ps1 2>&1 | Select-Object -Last 3' || true
    mkdir -p "$root/dist"
    scp -q -o BatchMode=yes "$HOST:C:/src/Sail/dist/Sail-windows-x64.zip" "$HOST:C:/src/Sail/dist/version.txt" "$root/dist/"
    ls -l "$root/dist"
    exit 0
    ;;
serve)
    sync
    remote 'Copy-Item C:\src\Sail\scripts\windows\prova\* C:\src\prova\ -Recurse -Force
schtasks /Run /TN SailServer | Out-Null; Start-Sleep 2
(Invoke-WebRequest http://localhost:8123/b.html -UseBasicParsing).StatusCode'
    exit 0
    ;;
--no-sync)
    shift
    ;;
*)
    sync
    ;;
esac

[[ $# -gt 0 ]] || { echo "usage: $0 sync | try-setup | try | again | do | release | input | shot | windows | log | stop | serve | [--no-sync] <command>" >&2; exit 2; }
ssh -o BatchMode=yes "$HOST" "Set-Location C:\\src\\Sail; $*; exit \$LASTEXITCODE"
