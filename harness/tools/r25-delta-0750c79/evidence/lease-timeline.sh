#!/bin/sh
# One gate opening on a real exit, watched to its end without a workbench
# open: every ten seconds what the status says of the gate (state, lease
# left, seconds open, counters) and of the wire, and what the guest can
# actually do (a name resolved, one request through the managed core).
# Stops two samples after the gate is no longer open, or after about eight minutes.
#   usage: sh lease-timeline.sh <binary> <label> <port>
set -u
B=$1
LABEL=$2
PORT=$3
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
E=$S/evidence
LOG=$E/lease-timeline-$LABEL.log
fresh() { ssh -F "$LIMA_HOME/$INST/ssh.config" -o ControlMaster=no -o ControlPath=none "lima-$INST" "$@" 2>&1; }
ask() { printf '%s\n' "$1" | fresh sh -s; }
daemons() { ps -axo pid=,ppid=,command= | LC_ALL=C awk '$4 == "gate-daemon" && $3 ~ /creance/ { n++ } END { print n + 0 }'; }
gate_of() {
  /usr/bin/python3 -I -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    print("status unreadable"); sys.exit()
g = d.get("gate") or {}
w = g.get("wire") or {}
c = g.get("counts") or {}
print("gate=%s wire=%s lease_left=%ss open_for=%ss max=%ss reason=%s counts=%s" % (
    g.get("state"), w.get("state"), g.get("lease_remaining_s"), g.get("open_for_s"),
    g.get("max_open_s"), (g.get("reason") or "")[:60], json.dumps(c, sort_keys=True, ensure_ascii=False)))
'
}
TOK=$S/serve-token-$PORT
api() { curl -s -m 20 -H "x-creance-token: $(cat "$TOK" 2>/dev/null)" "$@"; }
redact() {
  /usr/bin/python3 -I - "$1" <<'REDACT'
import re, sys
p = sys.argv[1]
t = open(p, encoding="utf-8", errors="replace").read()
t = re.sub(r"出口 [^ ）)]+", "出口 <redacted>", t)
t = re.sub(r"(?<![\d.])(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})(?![\d.])",
           lambda m: m.group(1) if m.group(1).startswith("127.") else "<ip>", t)
t = re.sub(r"session:[0-9a-fA-F-]+@", "session:<redacted>@", t)
t = re.sub(r"（epoch [0-9]+", "（epoch N", t)
open(p, "w", encoding="utf-8").write(t)
REDACT
}
SPID=""
body() {
echo "== $LABEL — $(basename "$B") — $(date +%T)"
t0=$(date +%s)
"$B" up > "$E/.up.txt" 2>&1
echo "   up rc=$? in $(( $(date +%s) - t0 ))s; gate daemons after up: $(daemons)"
rm -f "$E/.up.txt"
"$B" proxy-stop > /dev/null 2>&1
t0=$(date +%s)
"$B" proxy-start > "$E/.ps.txt" 2>&1
psrc=$?
echo "   proxy-start rc=$psrc in $(( $(date +%s) - t0 ))s"
rm -f "$E/.ps.txt"
[ $psrc = 0 ] || { echo "   the core did not start; stopping here"; exit 1; }
rm -f "$TOK"
"$B" serve --port "$PORT" > "$S/serve-$PORT.log" 2>&1 &
SPID=$!
i=0
while [ ! -s "$TOK" ] && [ $i -lt 80 ]; do sleep 0.25; i=$((i + 1)); done
t0=$(date +%s)
"$B" gate-open > "$E/.go.txt" 2>&1
gorc=$?
redact "$E/.go.txt"
echo "   gate-open rc=$gorc in $(( $(date +%s) - t0 ))s: $(grep -E '^(gate|wire):|^核心' "$E/.go.txt" | cut -c1-170 | tr '\n' ';')"
rm -f "$E/.go.txt"
t0=$(date +%s)
closed=0
i=0
while [ $i -lt 38 ]; do
  t=$(( $(date +%s) - t0 ))
  d=$(ask 'echo "dns=$(getent hosts github.com 2>/dev/null | wc -l | tr -d " ") https=$(curl -q -s -o /dev/null -m 8 -w "%{http_code}" https://github.com 2>/dev/null)"')
  st=$(api "http://127.0.0.1:$PORT/api/status" | gate_of)
  echo "   +${t}s guest[$d] daemons=$(daemons) | $st"
  case "$st" in gate=open*) closed=0 ;; gate=closed*) closed=$((closed + 1)) ;; esac
  [ $closed -ge 2 ] && break
  sleep 10
  i=$((i + 1))
done
}
end() {
if [ -n "$SPID" ]; then kill $SPID 2>/dev/null; wait $SPID 2>/dev/null; fi
rm -f "$TOK"
t0=$(date +%s)
"$B" gate-close > "$E/.close.txt" 2>&1
rc=$?
i=0
while [ "$(daemons)" != "0" ] && [ $i -lt 360 ]; do sleep 0.5; i=$((i + 1)); done
echo "   gate-close rc=$rc in $(( $(date +%s) - t0 ))s: $(tail -1 "$E/.close.txt" | cut -c1-60); daemons left: $(daemons), after about $((i / 2))s"
rm -f "$E/.close.txt"
echo "   guest after the close: $(ask 'echo "dns=$(getent hosts github.com 2>/dev/null | wc -l | tr -d " ") https=$(curl -q -s -o /dev/null -m 8 -w "%{http_code}" https://github.com 2>/dev/null)"')"
"$B" proxy-stop > /dev/null 2>&1
echo "   proxy-stop rc=$?"
echo "== done $(date +%T)"
}
rm -f "$LOG"
body > "$LOG" 2>&1
end >> "$LOG" 2>&1
redact "$LOG"
cat "$LOG"
