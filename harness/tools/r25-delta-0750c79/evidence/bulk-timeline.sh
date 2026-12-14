#!/bin/sh
# One bulk download from the guest through the managed exit, watched layer
# by layer every three seconds: on the host the ssh process that carries
# the reverse tunnel (its pid and age — a young one means the tunnel was
# raised again) and the gate daemon; in the guest the egress core's pid and
# the forwarder unit; and what the status says of the gate, the wire, the
# lease and the probe verdicts. Stops thirty seconds after the download
# ends, or after three minutes.
#   usage: sh bulk-timeline.sh <binary> <label> <port> <url>
set -u
B=$1
LABEL=$2
PORT=$3
URL=$4
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
E=$S/evidence
LOG=$E/bulk-timeline-$LABEL.log
fresh() { ssh -F "$LIMA_HOME/$INST/ssh.config" -o ControlMaster=no -o ControlPath=none "lima-$INST" "$@" 2>&1; }
ask() { printf '%s\n' "$1" | fresh sh -s; }
daemons() { ps -axo pid=,ppid=,command= | LC_ALL=C awk '$4 == "gate-daemon" && $3 ~ /creance/ { n++ } END { print n + 0 }'; }
# The reverse tunnel: the only ssh here that is given -N and -R.
tunnels() { ps -axo pid=,etime=,command= | LC_ALL=C awk '$3 ~ /ssh$/ && index($0, " -R ") && index($0, " -N") { printf "tunnel pid=%s age=%s; ", $1, $2 } END { print "" }'; }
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
print("gate=%s wire=%s lease=%ss reason=%s counts=%s" % (
    g.get("state"), w.get("state"), g.get("lease_remaining_s"),
    (g.get("reason") or "")[:30], json.dumps(keep, sort_keys=True, ensure_ascii=False)))
'
}
guest_line() {
  ask 'echo "core_pid=$(pgrep -x creance-egress | head -1) forwarder=$(systemctl --user is-active creance-wire 2>/dev/null) https=$(curl -q -s -o /dev/null -m 5 -w "%{http_code}" https://github.com 2>/dev/null) got=$(cat /tmp/creance-dl.got 2>/dev/null | tr -d "\n")"'
}
TOK=$S/serve-token-$PORT
api() { curl -s -m 20 -H "x-creance-token: $(cat "$TOK" 2>/dev/null)" "$@"; }
SPID=""
body() {
echo "== $LABEL — $(basename "$B") — $(date +%T)"
echo "   load: one download of $URL"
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
echo "   gate-open rc=$gorc in $(( $(date +%s) - t0 ))s: $(/usr/bin/python3 -I "$E/redact.py" "$E/.go.txt" | grep -E '^(gate|wire):|^核心' | cut -c1-170 | tr '\n' ';')"
rm -f "$E/.go.txt"
[ $gorc = 0 ] || { echo "   gate-open refused; stopping here"; kill $SPID 2>/dev/null; rm -f "$TOK"; exit 1; }
sleep 6
echo "   before: $(tunnels)$(guest_line) | $(api "http://127.0.0.1:$PORT/api/status" | gate_of)"
ask 'rm -f /tmp/creance-dl.txt /tmp/creance-dl.got
nohup sh -c '"'"'curl -q -s -o /dev/null -m 150 -w "%{http_code} %{size_download} bytes in %{time_total}s %{speed_download} B/s" "'"$URL"'" > /tmp/creance-dl.txt 2>&1; echo " rc=$?" >> /tmp/creance-dl.txt'"'"' > /dev/null 2>&1 < /dev/null &
echo started' > /dev/null
T0=$(date +%s)
ended=""
i=0
while [ $i -lt 60 ]; do
  t=$(( $(date +%s) - T0 ))
  echo "   +${t}s $(tunnels)$(guest_line) | $(api "http://127.0.0.1:$PORT/api/status" | gate_of)"
  if [ -z "$ended" ] && ask 'grep -q " rc=" /tmp/creance-dl.txt 2>/dev/null && echo done' | grep -q done; then
    ended=$t
    echo "   download ended at +${t}s: $(ask 'cat /tmp/creance-dl.txt' | tr '\n' ' ' | cut -c1-90)"
  fi
  [ -n "$ended" ] && [ $((t - ended)) -ge 30 ] && break
  sleep 2
  i=$((i + 1))
done
ask 'pkill -f "curl -q -s -o /dev/null -m 150" 2>/dev/null; rm -f /tmp/creance-dl.txt /tmp/creance-dl.got' > /dev/null
}
end() {
for p in $(lsof -nP -ti tcp:$PORT -sTCP:LISTEN 2>/dev/null); do kill $p 2>/dev/null; done
sleep 0.5
rm -f "$TOK"
t0=$(date +%s)
"$B" gate-close > "$E/.close.txt" 2>&1
rc=$?
i=0
while [ "$(daemons)" != "0" ] && [ $i -lt 360 ]; do sleep 0.5; i=$((i + 1)); done
echo "   gate-close rc=$rc in $(( $(date +%s) - t0 ))s: $(tail -1 "$E/.close.txt" | cut -c1-60); daemons left: $(daemons)"
rm -f "$E/.close.txt"
"$B" proxy-stop > /dev/null 2>&1
echo "   proxy-stop rc=$?"
echo "== done $(date +%T)"
}
rm -f "$LOG"
( body ) > "$LOG" 2>&1
end >> "$LOG" 2>&1
/usr/bin/python3 -I "$E/redact.py" "$LOG" > "$LOG.tmp" && mv "$LOG.tmp" "$LOG"
cat "$LOG"
