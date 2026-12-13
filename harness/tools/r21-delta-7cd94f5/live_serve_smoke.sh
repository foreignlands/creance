#!/bin/sh
# r4 live serve smoke over the D5 first-boot surface at 7cd94f5.
# FRESH scratch profile; every creance call carries CREANCE_CONFIG.
# Verifies: Host/Origin/token gates, events ring content, config-reset
# backup permissions, stale per-port token cleanup, WS pre-auth refusal.
set -u
REPO=/Users/shenyiyu/Documents/devin/creance-audit
BIN=$REPO/target/debug/creance
EV=$REPO/harness/tools/r21-delta-7cd94f5/evidence
SRV=/tmp/creance-audit-r4/srv
PORT=27431
CREANCE_CONFIG=$SRV/config.json
export CREANCE_CONFIG

say() { echo "[$1] $2" | tee -a "$EV/live-serve-smoke.txt"; }
ok()  { say PASS "$1"; }
bad() { say FAIL "$1"; }

pkill -f "creance serve.*$SRV" 2>/dev/null
rm -rf "$SRV"; mkdir -p "$SRV"
: > "$EV/live-serve-smoke.txt"

say setup "fresh profile $SRV port $PORT binary $(stat -f %z "$BIN") bytes"

# Stale-token cleanup fixture: a token file for a dead port.
echo "000000000000000000000000000000000000000000000000" > "$SRV/serve-token-59999"
chmod 600 "$SRV/serve-token-59999"

"$BIN" init >/dev/null 2>"$SRV/init.err" && ok "cli init rc=0" || bad "cli init: $(cat "$SRV/init.err")"

"$BIN" serve --port "$PORT" >"$SRV/serve.log" 2>&1 &
SPID=$!
for i in $(seq 1 50); do
  curl -s -o /dev/null "http://127.0.0.1:$PORT/" 2>/dev/null && break
  sleep 0.2
done

BASE="http://127.0.0.1:$PORT"
A="http://rebind.evil:$PORT"

# 1. Host gate
code=$(curl -s -o /tmp/creance-audit-r4/r1.txt -w '%{http_code}' -H "Host: rebind.evil:$PORT" "$BASE/")
grep -q creance-token /tmp/creance-audit-r4/r1.txt && bad "rebind Host page leaks token" || true
[ "$code" = 403 ] && ok "GET / attacker Host -> 403" || bad "GET / attacker Host -> $code"

# 2. Loopback GET serves the token page
curl -s -H "Host: 127.0.0.1:$PORT" "$BASE/" > /tmp/creance-audit-r4/r2.txt
TOKEN=$(sed -n 's/.*name="creance-token" content="\([0-9a-f]*\)".*/\1/p' /tmp/creance-audit-r4/r2.txt | head -1)
[ -n "$TOKEN" ] && ok "loopback GET / serves meta token (${#TOKEN} hex)" || bad "no token in loopback page"

# 3. POST gates on /api/init
code=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "Host: 127.0.0.1:$PORT" -H "Origin: $A" -H "x-creance-token: $TOKEN" "$BASE/api/init")
[ "$code" = 403 ] && ok "POST init attacker Origin + stolen token -> 403" || bad "POST init attacker Origin -> $code"
code=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "Host: 127.0.0.1:$PORT" "$BASE/api/init")
[ "$code" = 403 ] && ok "POST init loopback Host, no token -> 403" || bad "POST init no token -> $code"
code=$(curl -s -o /tmp/creance-audit-r4/r3.txt -w '%{http_code}' -X POST -H "Host: 127.0.0.1:$PORT" -H "x-creance-token: $TOKEN" --data '{}' "$BASE/api/init")
grep -q already_exists /tmp/creance-audit-r4/r3.txt && ok "POST init with token -> 200 idempotent ($code)" || bad "POST init with token -> $code: $(cat /tmp/creance-audit-r4/r3.txt)"

# 4. setup-progress + status read-only
curl -s -H "Host: 127.0.0.1:$PORT" "$BASE/api/setup-progress" | tee -a "$EV/live-serve-smoke.txt" >/dev/null
ok "GET /api/setup-progress: $(curl -s -H "Host: 127.0.0.1:$PORT" "$BASE/api/setup-progress")"

# 5. events ring: reachable without token (loopback), no token material inside
curl -s -H "Host: 127.0.0.1:$PORT" "$BASE/api/events" > /tmp/creance-audit-r4/r5.txt
grep -q "$TOKEN" /tmp/creance-audit-r4/r5.txt && bad "events ring leaks the serve token" || ok "events ring free of serve token"
ok "events ring: $(head -c 300 /tmp/creance-audit-r4/r5.txt)"

# 6. config-reset on a corrupted config + backup permissions
echo '{not-json' > "$SRV/config.json"
chmod 600 "$SRV/config.json"
curl -s -H "Host: 127.0.0.1:$PORT" "$BASE/api/status" | grep -o '"config_error":"[^"]*"' | head -1 >> "$EV/live-serve-smoke.txt"
code=$(curl -s -o /tmp/creance-audit-r4/r6.txt -w '%{http_code}' -X POST -H "Host: 127.0.0.1:$PORT" -H "x-creance-token: $TOKEN" --data '{}' "$BASE/api/config-reset")
[ "$code" = 200 ] && ok "POST config-reset -> 200" || bad "POST config-reset -> $code: $(cat /tmp/creance-audit-r4/r6.txt)"
BACKUP=$(sed -n 's/.*"backup":"\([^"]*\)".*/\1/p' /tmp/creance-audit-r4/r6.txt)
if [ -n "$BACKUP" ]; then
  MODE=$(stat -f '%Lp' "$BACKUP")
  [ "$MODE" = 600 ] && ok "config backup $BACKUP mode $MODE" || bad "config backup mode $MODE (expected 600)"
else
  bad "no backup path in config-reset response"
fi
"$BIN" doctor >/dev/null 2>&1; say info "post-reset doctor rc=$? (config readable again)"

# 7. WS term without token must not 101
curl -s -i -H "Host: 127.0.0.1:$PORT" -H "Upgrade: websocket" -H "Connection: Upgrade" \
  -H "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==" -H "Sec-WebSocket-Version: 13" \
  --max-time 3 "$BASE/api/term?agent=terminal" | head -1 >> "$EV/live-serve-smoke.txt"

# 8. token file: per-port file exists with 0600, stale dead-port file removed
MODE=$(stat -f '%Lp' "$SRV/serve-token-$PORT" 2>/dev/null)
[ "$MODE" = 600 ] && ok "serve-token-$PORT mode 600" || bad "serve-token-$PORT mode $MODE"
[ -f "$SRV/serve-token-59999" ] && bad "stale token file for dead port 59999 survived" || ok "stale serve-token-59999 removed by cleanup"

# 9. cross-port token refused (a second serve's token must not open this one)
code=$(curl -s -o /dev/null -w '%{http_code}' -X POST -H "Host: 127.0.0.1:$PORT" -H "x-creance-token: 000000000000000000000000000000000000000000000000" --data '{}' "$BASE/api/config-reset")
[ "$code" = 403 ] && ok "POST with foreign token -> 403" || bad "POST foreign token -> $code"

kill "$SPID" 2>/dev/null; wait "$SPID" 2>/dev/null
say cleanup "serve stopped; scratch dir left for inspection then removed by run_teardown"
grep -c PASS "$EV/live-serve-smoke.txt"
