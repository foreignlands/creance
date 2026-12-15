#!/bin/sh
# Round 13 GET-only probe with the audit's own build of 6cea56c.
# usage: sh probe30.sh <port>
# A throwaway profile under /tmp; serve is killed and the profile removed at
# the end (variables are all defined outside the log group; appends use >>).
set -u
PORT=${1:?usage: probe30.sh <port>}
HERE=$(cd "$(dirname "$0")" && pwd)
WS=/tmp/creance-audit-r13
BIN=$WS/target30/debug/creance
LOG=$HERE/probe30-$PORT.log
P=$WS/probe-profile-$PORT
TOK=$P/serve-token-$PORT
rm -f "$LOG"
rm -rf "$P"
/usr/bin/python3 -I "$HERE/probe30.py" plant "$P" >> "$LOG" 2>&1
LIMA_HOME=$P/lima CREANCE_CONFIG=$P/config.json "$BIN" serve --port "$PORT" > "$P/serve.log" 2>&1 &
SPID=$!
i=0
while [ ! -s "$TOK" ] && [ $i -lt 80 ]; do sleep 0.25; i=$((i + 1)); done
if [ -s "$TOK" ]; then
  /usr/bin/python3 -I "$HERE/probe30.py" probe "$PORT" "$TOK" >> "$LOG" 2>&1
else
  echo "   serve did not bind within 20s; see serve.log" >> "$LOG"
fi
kill "$SPID" 2>/dev/null
sleep 0.5
kill -9 "$SPID" 2>/dev/null
LEFT=$(lsof -nP -ti tcp:$PORT -sTCP:LISTEN 2>/dev/null | wc -l | tr -d ' ')
echo "   serve listeners left on $PORT: $LEFT" >> "$LOG"
rm -rf "$P"
rm -f "$TOK"
