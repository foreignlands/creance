#!/bin/sh
# The panel's own installers through the managed exit, the second sitting:
# the gate is opened on purpose (core started, then `gate-open`), a sampler
# writes the gate's state, lease and counters every ten seconds while the
# named installers run, and every answer is read back with the panel's own
# check and a terminal. A refused gate-open ends the run.
#   usage: sh after-install-r11.sh <binary> <label> <port> <agent-id>...
set -u
B=$1
LABEL=$2
PORT=$3
shift 3
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
E=$S/evidence
LOG=$E/after-install-$LABEL.log
fresh() { ssh -F "$LIMA_HOME/$INST/ssh.config" -o ControlMaster=no -o ControlPath=none "lima-$INST" "$@" 2>&1; }
ask() { printf '%s\n' "$1" | fresh sh -s; }
daemons() { ps -axo pid=,ppid=,command= | LC_ALL=C awk '$4 == "gate-daemon" && $3 ~ /creance/ { n++ } END { print n + 0 }'; }
tunnels() { ps -axo pid=,etime=,command= | LC_ALL=C awk '$3 ~ /ssh$/ && index($0, " -R ") && index($0, " -N") { printf "tunnel pid=%s age=%s; ", $1, $2 } END { print ""}'; }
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
post() { api -X POST -H "content-type: application/json" -d "$2" "http://127.0.0.1:$PORT$1"; }
term() { /usr/bin/python3 -I "$E/ws-term.py" $PORT "$(cat "$TOK")" "$1" "$2" "${3:-6}"; }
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
said() { redact "$2"; grep -E "$3" "$2" | head -6 | cut -c1-150 | tr '\n' ';'; rm -f "$2"; }
guest_line() { ask 'echo "dns=$(getent hosts github.com 2>/dev/null | wc -l | tr -d " ") https=$(curl -q -s -o /dev/null -m 8 -w "%{http_code}" https://github.com 2>/dev/null)"'; }

SPID=""
SAMPLER=""
body() {
echo "== $LABEL — $(basename "$B") — $(date +%T) — agents: $*"
t0=$(date +%s)
"$B" up > "$E/.up.txt" 2>&1
echo "   up rc=$? in $(( $(date +%s) - t0 ))s"
echo "      $(said x "$E/.up.txt" 'Environment is up|未安装|警告')"
"$B" proxy-stop > /dev/null 2>&1
t0=$(date +%s)
"$B" proxy-start > "$E/.ps.txt" 2>&1
psrc=$?
echo "   proxy-start rc=$psrc in $(( $(date +%s) - t0 ))s"
rm -f "$E/.ps.txt"
[ $psrc = 0 ] || { echo "   the core did not start; stopping here"; kill $SPID 2>/dev/null; rm -f "$TOK"; exit 1; }
rm -f "$TOK"
"$B" serve --port "$PORT" > "$S/serve-$PORT.log" 2>&1 &
SPID=$!
i=0
while [ ! -s "$TOK" ] && [ $i -lt 80 ]; do sleep 0.25; i=$((i + 1)); done
t0=$(date +%s)
"$B" gate-open > "$E/.go.txt" 2>&1
gorc=$?
echo "   gate-open rc=$gorc in $(( $(date +%s) - t0 ))s: $(said x "$E/.go.txt" '^(gate|wire):|^核心')"
[ $gorc = 0 ] || { echo "   gate-open refused; stopping here"; kill $SAMPLER $SPID 2>/dev/null; rm -f "$TOK"; exit 1; }
T0=$t0
( i=0
  while [ $i -lt 90 ]; do
    echo "      +$(( $(date +%s) - T0 ))s $(tunnels)[$(api "http://127.0.0.1:$PORT/api/status" | gate_of)]"
    sleep 10
    i=$((i + 1))
  done ) &
SAMPLER=$!
sleep 12
echo "   guest before: [$(guest_line)]"

for id in "$@"; do
  echo "   --- $id at +$(( $(date +%s) - T0 ))s"
  echo "   detect before: $(post /api/agents/detect "{\"id\":\"$id\"}")"
  s0=$(date +%s)
  answer=$(curl -s -m 420 -X POST -H "content-type: application/json" -H "x-creance-token: $(cat "$TOK")" -d "{\"id\":\"$id\"}" "http://127.0.0.1:$PORT/api/agents/install")
  echo "   install $id in $(( $(date +%s) - s0 ))s: $(printf '%s' "$answer" | cut -c1-300)"
  echo "   detect after: $(post /api/agents/detect "{\"id\":\"$id\"}")"
  echo "   where:"
  ask 'ls -l "$HOME/.local/bin" "$HOME/.opencode/bin" 2>/dev/null | grep -v ":" | cut -c1-150' | sed 's/^/      /'
  case "$answer" in *'"ok":true'*)
    echo "   terminal $id --version:"
    term "$id" '--version' 12 | grep -E 'HANDSHAKE|OUT' | cut -c1-200 | sed 's/^/      /' ;;
  esac
  echo "   gate now: [$(api "http://127.0.0.1:$PORT/api/status" | gate_of)]"
  echo "   guest now: [$(guest_line)]"
done
echo "   --- all four, detected:"
for id in claude-code kiro opencode goose; do
  echo "      $id: $(post /api/agents/detect "{\"id\":\"$id\"}")"
done
echo "   --- ninety seconds after the last installer, the sampler still running:"
sleep 95
echo "   gate: [$(api "http://127.0.0.1:$PORT/api/status" | gate_of)]"
echo "   guest: [$(guest_line)] core_pid=$(ask 'pgrep -x creance-egress | head -1')"
kill $SAMPLER 2>/dev/null
}
end() {
# `body` runs in a subshell, so a bail-out inside it cannot skip this part.
for p in $(lsof -nP -ti tcp:$PORT -sTCP:LISTEN 2>/dev/null); do kill $p 2>/dev/null; done
sleep 0.5
rm -f "$TOK"
t0=$(date +%s)
"$B" up > "$E/.up.txt" 2>&1
echo "   up again rc=$? in $(( $(date +%s) - t0 ))s"
echo "      $(said x "$E/.up.txt" 'Environment is up|未安装|警告')"
t0=$(date +%s)
"$B" gate-close > "$E/.close.txt" 2>&1
rc=$?
i=0
while [ "$(daemons)" != "0" ] && [ $i -lt 360 ]; do sleep 0.5; i=$((i + 1)); done
echo "   gate-close rc=$rc in $(( $(date +%s) - t0 ))s: $(tail -1 "$E/.close.txt" | cut -c1-60); daemons left: $(daemons), after about $((i / 2))s"
rm -f "$E/.close.txt"
"$B" proxy-stop > /dev/null 2>&1
echo "   proxy-stop rc=$?"
echo "== done $(date +%T)"
}
rm -f "$LOG"
( body "$@" ) > "$LOG" 2>&1
end >> "$LOG" 2>&1
redact "$LOG"
cat "$LOG"
