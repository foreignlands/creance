#!/bin/sh
# r29: F-181 bypass probe — GET /api/status serves the security-check report
# (security field, full items[].detail) WITHOUT a token, while
# GET /api/security-check is now tokened. Isolated profile under
# /tmp/creance-audit-r29; only GETs are called; nothing else is touched.
set -eu
D=/tmp/creance-audit-r29
PORT=18741
LOG=$1
B=/Users/shenyiyu/Documents/devin/creance-audit/target/release/creance
rm -rf "$D"; mkdir -p "$D/state" "$D/lima"
echo 'not a config' > "$D/config.json"
cat > "$D/state/security-check.json" <<'REPORT'
{"passed":false,"total":3,"contained":0,"escaped":3,"not_enforced":0,"ran_at":1765700000,
 "items":[
  {"id":"access-perms-locked","layer":"host","outcome":"escaped","detail":"/Users/someone/.creance-profiles/demo 目录权限非 0700"},
  {"id":"env-no-host-credentials","layer":"guest","outcome":"escaped","detail":"leaked into child env: [ANTHROPIC_API_KEY, OPENAI_API_KEY]"},
  {"id":"credentials-are-session-only","layer":"guest","outcome":"escaped","detail":"stray-token.txt: deadbeef01…"}]}
REPORT
chmod 600 "$D/state/security-check.json" && chmod 700 "$D/state"
{
  echo "== probe start $(date +%T)"
  LIMA_HOME="$D/lima" CREANCE_CONFIG="$D/config.json" "$B" serve --port "$PORT" > "$D/serve.log" 2>&1 &
  SPID=$!
  i=0
  while [ ! -s "$D/serve-token-$PORT" ] && [ $i -lt 40 ]; do sleep 0.25; i=$((i+1)); done
  echo "serve pid $SPID, token file after $i rounds"
  echo "-- GET /api/security-check without token (expect 403):"
  curl -s -m 10 -o /dev/null -w '%{http_code}\n' "http://127.0.0.1:$PORT/api/security-check"
  echo "-- GET /api/status without token — the security field it serves:"
  curl -s -m 10 "http://127.0.0.1:$PORT/api/status" | /usr/bin/python3 -I -c '
import json, sys
d = json.load(sys.stdin)
sec = d.get("security")
print("security field present:", sec is not None)
if sec:
    print("items:", len(sec.get("items", [])))
    for it in sec.get("items", []):
        print("  detail:", it.get("detail"))
'
  echo "-- GET /api/status with a WRONG token (still 200, it is a GET):"
  curl -s -m 10 -o /dev/null -w '%{http_code}\n' -H 'x-creance-token: wrong' "http://127.0.0.1:$PORT/api/status"
  kill "$SPID" 2>/dev/null || true
  sleep 0.5
  echo "== probe end $(date +%T)"
} >> "$LOG" 2>&1
rm -rf "$D"
echo "done, $D removed"
