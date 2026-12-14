#!/bin/sh
# One gate opening on a real exit, with load through the managed core, watched
# the way the workbench would see it. Thirty seconds of quiet first; then
# either the panel's Claude installer (mode "claude"), or one large download
# from the guest (mode "download"); then every ten seconds the gate's state,
# lease, counters and the wire, and what the guest can do. Stops two samples
# after the gate is no longer open, or after about six minutes.
#   usage: sh load-timeline.sh <binary> <label> <port> <claude|download>
set -u
B=$1
LABEL=$2
PORT=$3
MODE=$4
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
E=$S/evidence
LOG=$E/load-timeline-$LABEL.log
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
keep = {k: v for k, v in c.items() if k != "wire_probe_route"}
print("gate=%s wire=%s lease_left=%ss open_for=%ss reason=%s counts=%s" % (
    g.get("state"), w.get("state"), g.get("lease_remaining_s"), g.get("open_for_s"),
    (g.get("reason") or "")[:40], json.dumps(keep, sort_keys=True, ensure_ascii=False)))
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
guest_line() { ask 'echo "dns=$(getent hosts github.com 2>/dev/null | wc -l | tr -d " ") https=$(curl -q -s -o /dev/null -m 8 -w "%{http_code}" https://github.com 2>/dev/null)"'; }
SPID=""
body() {
echo "== $LABEL — $(basename "$B") — $(date +%T) — load: $MODE"
t0=$(date +%s)
"$B" up > /dev/null 2>&1
echo "   up rc=$? in $(( $(date +%s) - t0 ))s; gate daemons after up: $(daemons)"
"$B" proxy-stop > /dev/null 2>&1
"$B" proxy-start > /dev/null 2>&1
echo "   proxy-start rc=$?"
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
[ $gorc = 0 ] || { echo "   gate-open refused; stopping here"; exit 1; }
t0=$(date +%s)
sample() {
  t=$(( $(date +%s) - t0 ))
  echo "   +${t}s guest[$(guest_line)] | $(api "http://127.0.0.1:$PORT/api/status" | gate_of)"
}
sample
sleep 15
sample
sleep 14
tload=$(date +%s)
case "$MODE" in
  claude)
    echo "   load: the panel's installer for claude-code, started at +$(( tload - t0 ))s"
    ( answer=$(curl -s -m 420 -X POST -H "content-type: application/json" -H "x-creance-token: $(cat "$TOK")" -d '{"id":"claude-code"}' "http://127.0.0.1:$PORT/api/agents/install")
      echo "   load: installer answered after $(( $(date +%s) - tload ))s: $(printf '%s' "$answer" | cut -c1-160)" ) &
    ;;
  download)
    echo "   load: one 150 MB download from the guest through the managed core, started at +$(( tload - t0 ))s"
    ask 'nohup sh -c '"'"'curl -q -s -o /dev/null -m 300 -w "%{http_code} %{size_download} bytes %{speed_download} B/s" "https://speed.cloudflare.com/__down?bytes=150000000" > /tmp/creance-dl.txt 2>&1; echo " rc=$?" >> /tmp/creance-dl.txt'"'"' > /dev/null 2>&1 < /dev/null &
echo started'
    ( i=0
      while [ $i -lt 64 ]; do
        sleep 5
        if ask 'grep -q " rc=" /tmp/creance-dl.txt 2>/dev/null && echo done' | grep -q done; then break; fi
        i=$((i + 1))
      done
      echo "   load: download ended after $(( $(date +%s) - tload ))s: $(ask 'cat /tmp/creance-dl.txt 2>/dev/null' | tr '\n' ' ' | cut -c1-80)" ) &
    ;;
esac
LOADPID=$!
closed=0
i=0
while [ $i -lt 33 ]; do
  sample
  case "$(api "http://127.0.0.1:$PORT/api/status" | gate_of)" in gate=closed*) closed=$((closed + 1)) ;; *) closed=0 ;; esac
  [ $closed -ge 2 ] && break
  sleep 9
  i=$((i + 1))
done
# Only the load is waited for: a bare `wait` would also wait for serve.
wait $LOADPID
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
echo "   guest after the close: [$(guest_line)]"
ask 'rm -f /tmp/creance-dl.txt'
"$B" proxy-stop > /dev/null 2>&1
echo "   proxy-stop rc=$?"
echo "== done $(date +%T)"
}
rm -f "$LOG"
body > "$LOG" 2>&1
end >> "$LOG" 2>&1
redact "$LOG"
cat "$LOG"
