#!/bin/bash
# Measures Sail's memory with some pages open, away from the real session:
#
#   scripts/memory-bench.sh https://www.youtube.com/ wikipedia.org
#   WAIT=60 scripts/memory-bench.sh …        # seconds before measuring (30)
#   SAIL_BIN=… scripts/memory-bench.sh …     # another build (target/release/sail)
#
# The data folder is target/bench-data: its adblock lists are downloaded and
# compiled at the first run and kept, so later runs measure only the pages.
# The session is emptied before each run; Sail is closed after measuring.
# Nothing in the real data folder is read or written.

set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${SAIL_BIN:-target/release/sail}"
WAIT="${WAIT:-30}"
DATA="${SAIL_BENCH_DATA:-target/bench-data}"
[ -x "$BIN" ] || cargo build --release -p sail
mkdir -p "$DATA"
rm -f "$DATA/session.json"

SAIL_DATA_DIR="$DATA" "$BIN" "$@" > "$DATA/bench.log" 2>&1 &
PID=$!
sleep "$WAIT"
echo "Sail con: $*  (dopo ${WAIT} s)"
swift scripts/memory.swift "$PID"
kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
