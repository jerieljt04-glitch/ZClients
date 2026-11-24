#!/bin/bash
# Run the 3.0 self-tests on a scratch home holding a copy of the Test app's
# profiles (never the real ones). Prints each test's verdict lines.
set -uo pipefail
cd "$(dirname "$0")/.."
APP="src-tauri/target/universal-apple-darwin/release/bundle/macos/ZClients 3 Test.app"
BIN="$APP/Contents/MacOS/zclients-tauri"
[ -x "$BIN" ] || { echo "build it first: make test-app"; exit 1; }
SCRATCH="$(mktemp -d -t zc3-selftest)"
DATA="$SCRATCH/Library/Application Support/ZPortSwift Test"
mkdir -p "$DATA"
SRC="$HOME/Library/Application Support/ZPortSwift Test"
for f in clients.json settings.json; do [ -f "$SRC/$f" ] && cp "$SRC/$f" "$DATA/"; done
status=0
run() {
  local mode=$1 log="$SCRATCH/$1.log"
  HOME="$SCRATCH" ZCLIENTS_SELFTEST="$mode" ZCLIENTS_NO_EXTERNAL=1 "$BIN" >"$log" 2>&1 &
  local pid=$!
  for _ in $(seq 1 140); do kill -0 $pid 2>/dev/null || break; sleep 0.5; done
  if kill -0 $pid 2>/dev/null; then kill $pid; echo "$mode: did not finish"; status=1; fi
  grep -E "ISOLATION (PASS|FAIL)|SELFTEST (done|find|suggestions|Meet)|PERF (window|chrome)|blocked by" "$log" | sed "s/^/$mode: /"
  grep -q "FAIL" "$log" && status=1
}
run chrome
run isolation
run isolation-check
echo "logs: $SCRATCH"
exit $status
