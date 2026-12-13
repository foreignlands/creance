#!/bin/sh
# R19 finding F-134: a second `serve` on the same profile overwrites the
# per-profile token file; the first serve keeps its in-memory token, so any
# CLI/script that reads <profile>/serve-token now gets 403 from the still
# running first serve. argv: BIN PORT1 PORT2 PROFILE_DIR
set -eu
BIN=$1
PORT1=$2
PORT2=$3
PROFILE=$4
TMP=$(mktemp -d /tmp/creance-r19-token.XXXXXX)
PID2=
cleanup() { if [ -n "$PID2" ]; then kill "$PID2" 2>/dev/null || true; fi; rm -rf "$TMP"; }
trap cleanup EXIT INT TERM

page_token() { # port
  curl -s -H "Host: 127.0.0.1:$1" "http://127.0.0.1:$1/" |
    grep -o 'creance-token" content="[0-9a-f]*' | head -1 | sed 's/.*content="//'
}

T1=$(page_token "$PORT1")
echo "serve1 (:$PORT1) page token: ${T1:0:12}…"
echo "profile token file before : $(cat "$PROFILE/serve-token")"
CREANCE_CONFIG="$PROFILE/config.json" nohup "$BIN" serve --port "$PORT2" >"$TMP/serve2.log" 2>&1 &
PID2=$!
i=0
while [ "$i" -lt 100 ]; do
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: 127.0.0.1:$PORT2" "http://127.0.0.1:$PORT2/api/status" 2>/dev/null || true)
  [ "$code" = "200" ] && break
  i=$((i + 1)); sleep 0.1
done
echo "serve2 (:$PORT2) pid=$PID2 log=$(cat "$TMP/serve2.log")"
T2=$(cat "$PROFILE/serve-token")
echo "serve2 page token: $(page_token "$PORT2" | cut -c1-12)…"
echo "profile token file after  : ${T2:0:12}…"
[ "$T1" != "$T2" ] && echo "PASS token file overwritten by second serve" || echo "FAIL token file unchanged"
echo "PASS? file token vs serve1 (expect 403): $(curl -s -o /dev/null -w '%{http_code}' -X POST \
  -H "Host: 127.0.0.1:$PORT1" -H "x-creance-token: $T2" -H 'Content-Length: 2' -d '{}' \
  "http://127.0.0.1:$PORT1/api/agents/detect")"
echo "serve1 page token vs serve1 (expect 404 business): $(curl -s -o /dev/null -w '%{http_code}' -X POST \
  -H "Host: 127.0.0.1:$PORT1" -H "x-creance-token: $T1" -H 'Content-Length: 2' -d '{}' \
  "http://127.0.0.1:$PORT1/api/agents/detect")"
kill "$PID2" 2>/dev/null || true
PID2=
sleep 0.3
T3=$(cat "$PROFILE/serve-token")
echo "token file after serve2 exited: ${T3:0:12}… (stale for the still-running serve1)"
echo "PASS? stale file token vs serve1 still running (expect 403): $(curl -s -o /dev/null -w '%{http_code}' -X POST \
  -H "Host: 127.0.0.1:$PORT1" -H "x-creance-token: $T3" -H 'Content-Length: 2' -d '{}' \
  "http://127.0.0.1:$PORT1/api/agents/detect")"
