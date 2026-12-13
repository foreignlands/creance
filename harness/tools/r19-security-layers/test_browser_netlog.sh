#!/bin/sh
# R19 finding F-133: real-browser proof that /desktop.html cannot connect.
# Headless Chrome loads the host-served desktop viewer (browser mode) and its
# netlog records the exact WebSocket handshake rejection. No guest needed: the
# rejection happens before any RFB byte. argv: PORT SCRATCH_DIR
set -eu
PORT=${1:-5173}
SCRATCH=${2:-$(mktemp -d /tmp/creance-r19-chrome.XXXXXX)}
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
if [ ! -x "$CHROME" ]; then
  echo "SKIP: headless Chrome not installed"
  exit 0
fi
PROF="$SCRATCH/chrome-prof-r19"
NETLOG="$SCRATCH/chrome-netlog-r19.json"
rm -rf "$PROF" "$NETLOG"
"$CHROME" --headless --no-sandbox --disable-gpu --disable-crashpad \
  --no-first-run --no-default-browser-check \
  --user-data-dir="$PROF" --virtual-time-budget=8000 \
  --log-net-log="$NETLOG" --net-log-capture-mode=IncludeSensitive \
  --enable-logging=stderr --log-level=0 \
  --dump-dom "http://127.0.0.1:$PORT/desktop.html" \
  >"$SCRATCH/chrome-dom-r19.html" 2>"$SCRATCH/chrome-stderr-r19.log" || true
echo "--- desktop.html DOM (status line; token was injected)"
grep -o 'id="desktop-status">[^<]*' "$SCRATCH/chrome-dom-r19.html" | head -1 || true
grep -o 'creance-token" content="[0-9a-f]*' "$SCRATCH/chrome-dom-r19.html" | head -1 || true
echo "--- console lines mentioning the WebSocket"
grep -E "CONSOLE|WebSocket|websocket" "$SCRATCH/chrome-stderr-r19.log" | head -5 || true
echo "--- netlog handshake error (authoritative: Chrome's own message)"
python3 - "$NETLOG" <<'PY'
import json
import sys

path = sys.argv[1]
raw = open(path).read()
try:
    events = json.loads(raw)["events"]
except Exception:
    events = []
found = []
for ev in events:
    msg = (ev.get("params") or {}).get("message")
    if msg and "WebSocket" in msg:
        found.append(msg)
if not found:
    # fall back to raw search (netlog may be one JSON doc or an array)
    idx = raw.find("WebSocket handshake")
    print(raw[max(0, idx - 120):idx + 240] if idx >= 0 else "no WebSocket handshake error found")
else:
    for msg in found[:3]:
        print("NETLOG:", msg)
PY
