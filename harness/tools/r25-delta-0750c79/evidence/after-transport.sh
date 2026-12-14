#!/bin/sh
# The transport batch on the real guest (F-157 and what the audit of it
# found; F-156; F-158): the panel's answers, the terminal and the gate's
# material are the same with the connection reading no host configuration,
# and the panel's own installers get one more chance on a healthy guest.
# Built on the F-153 script: sections A to E are its.
# Original header follows.
# The agent panel against the guest's reality (F-153), before and after, on
# the real guest. Nothing here stands in for the product: every answer is
# one the binary itself got from the workbench's own endpoints — what the
# panel reports for each agent, what the terminal it opens runs, and what
# `up` says is missing. The commands planted under the guest's home
# directory stand for what an installer leaves there (the installers were
# read for where they put things; running them needs a network the guest
# may not have). "Before" is the N8 second version (what main was before
# this change, for these endpoints); "after" is the branch build.
set -u
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
E=$S/evidence
REPO=/Users/shenyiyu/Documents/devin/creance
BEFORE=$REPO/target/release/creance-main-0bbd6f7
AFTER=$REPO/target/release/creance-transport
LOG=$E/after-transport.log
PY=/usr/bin/python3
PORT=50772
NAMES="claude codex gemini aider goose kiro-cli"
IDS="claude-code codex opencode gemini-cli aider goose kiro"

fresh() { ssh -F "$LIMA_HOME/$INST/ssh.config" -o ControlMaster=no -o ControlPath=none "lima-$INST" "$@" 2>&1; }
# Every script goes in on stdin: a command line loses its quotes on the way.
ask() { printf '%s\n' "$1" | fresh sh -s; }
running() { limactl list --json 2>/dev/null | grep -q '"status":"Running"'; }
ensure_up() {
  running && return 0
  limactl start "$INST" > /dev/null 2>&1
  running
}
plant() {
  fresh sh -s <<'PLANT'
mkdir -p "$HOME/.local/bin" "$HOME/.opencode/bin"
for n in claude codex gemini aider goose kiro-cli; do printf '#!/bin/sh\necho FAKE-RAN $0\n' > "$HOME/.local/bin/$n"; chmod 755 "$HOME/.local/bin/$n"; done
printf '#!/bin/sh\necho FAKE-RAN $0\n' > "$HOME/.opencode/bin/opencode"; chmod 755 "$HOME/.opencode/bin/opencode"
echo "planted: $(ls "$HOME/.local/bin" "$HOME/.opencode/bin" | grep -v ':$' | tr '\n' ' ')"
PLANT
}
unplant() {
  fresh sh -s <<'UNPLANT'
rm -rf "$HOME/.local/bin" "$HOME/.opencode"; rmdir "$HOME/.local" 2>/dev/null
echo "left under home: $(ls -d "$HOME/.local" "$HOME/.opencode" 2>/dev/null | wc -l | tr -d ' ')"
UNPLANT
}
api() { curl -s -m 90 -H "x-creance-token: $(cat "$TOK" 2>/dev/null)" "$@"; }
post() { api -X POST -H 'content-type: application/json' -d "$2" "http://127.0.0.1:$PORT$1"; }
start_serve() {
  TOK=$S/serve-token-$PORT
  rm -f "$TOK"
  "$1" serve --port $PORT > "$S/serve-$PORT.log" 2>&1 &
  SPID=$!
  i=0; while [ ! -s "$TOK" ] && [ $i -lt 80 ]; do sleep 0.25; i=$((i + 1)); done
  [ -s "$TOK" ]
}
stop_serve() { kill $SPID 2>/dev/null; wait $SPID 2>/dev/null; rm -f "$TOK"; }
detect_all() { for id in $IDS; do printf '%s=%s ' "$id" "$(post /api/agents/detect "{\"id\":\"$id\"}")"; done; echo; }
installable() {
  api "http://127.0.0.1:$PORT/api/agents" | $PY -c '
import json, sys
for a in json.load(sys.stdin):
    if not a["installable"]:
        print("   not installable: %s — %s" % (a["id"], a["note"]))
'
}
term() { $PY -I "$E/ws-term.py" $PORT "$(cat "$TOK")" "$1" "$2" "${3:-6}"; }
close_gate() {
  "$AFTER" gate-close > "$E/.close.txt" 2>&1; rc=$?
  i=0; while [ -n "$(pgrep -f 'gate-daemon /tmp/creance-j1-1213')" ] && [ $i -lt 60 ]; do sleep 0.5; i=$((i + 1)); done
  echo "   gate-close rc=$rc: $(tail -1 "$E/.close.txt" | cut -c1-60); daemons left: $(pgrep -f 'gate-daemon /tmp/creance-j1-1213' | wc -l | tr -d ' ')"
  rm -f "$E/.close.txt"
}
up_says() { "$1" up 2>&1 | grep -E '未安装|工具链|Environment is up|警告' | cut -c1-200; }

{
echo "== $(date '+%Y-%m-%d %H:%M:%S') F-153 on the real guest ($INST)"
echo "   before: $($BEFORE --version 2>&1 | head -1) / after: $($AFTER --version 2>&1 | head -1)"
ensure_up || { echo "the guest is not running"; exit 1; }
echo "   guest: $(ask 'echo "PATH=$PATH home=$HOME user=$(id -un)"; for c in npm pip pipx; do printf "%s=%s " $c "$(command -v $c 2>/dev/null || echo none)"; done; echo')"
echo "   to begin with: $(ask 'ls -d "$HOME/.local" "$HOME/.opencode" 2>/dev/null | wc -l | tr -d " "') of 2 directories exist"

echo "== A. nothing installed — BEFORE"
start_serve "$BEFORE" || { echo "serve (before) did not come up"; exit 1; }
echo "   detect: $(detect_all)"
installable
stop_serve

echo "== B. commands planted under the home directory — BEFORE"
plant
start_serve "$BEFORE" || { echo "serve (before) did not come up"; exit 1; }
echo "   detect: $(detect_all)"
echo "   terminal claude-code:"; term claude-code "" 5 | sed 's/^/      /'
echo "   bare terminal, typed: command -v claude"; term terminal 'command -v claude opencode' 6 | sed 's/^/      /'
stop_serve
echo "   up (before) says:"; up_says "$BEFORE" | sed 's/^/      /'
close_gate

echo "== C. the same guest — AFTER"
start_serve "$AFTER" || { echo "serve (after) did not come up"; exit 1; }
echo "   detect: $(detect_all)"
installable
echo "   terminal claude-code:"; term claude-code "" 5 | sed 's/^/      /'
echo "   terminal opencode:"; term opencode "" 5 | sed 's/^/      /'
echo "   bare terminal, typed: command -v claude opencode"; term terminal 'command -v claude opencode' 6 | sed 's/^/      /'
echo "   bare terminal, typed: echo \$PATH"; term terminal 'echo PATH-IS $PATH' 6 | grep -E 'OUT' | sed 's/^/      /'
echo "   bare terminal, typed: agent and display"; term terminal 'echo "agent=[$SSH_AUTH_SOCK] display=[$DISPLAY]"' 6 | grep -E 'OUT' | grep -v 'echo ' | sed 's/^/      /'
stop_serve
echo "   up (after) says:"; up_says "$AFTER" | sed 's/^/      /'
echo "   status (after) reminders:"; "$AFTER" status 2>&1 | grep -i -E 'claude|agent|提醒' | cut -c1-200 | sed 's/^/      /'

echo "== D. planted commands taken out again — AFTER"
unplant
start_serve "$AFTER" || { echo "serve (after) did not come up"; exit 1; }
echo "   detect: $(detect_all)"
stop_serve
echo "   up (after) says:"; up_says "$AFTER" | sed 's/^/      /'

echo "== F. the new build: up opens the gate — the material in the guest"
up_says "$AFTER" | sed 's/^/      /'
d=$(pgrep -f 'gate-daemon /tmp/creance-j1-1213' | head -1)
echo "   gate daemon: $(pgrep -f 'gate-daemon /tmp/creance-j1-1213' | wc -l | tr -d ' ') running, from $(ps -o command= -p "$d" 2>/dev/null | awk '{print $1}' | sed 's#.*/##')"
echo "   host markers: $(ls "$LIMA_HOME/$INST" | grep -E 'synced' | tr '\n' ' ')| gate marker's port: $(cut -d: -f1 "$LIMA_HOME/$INST/.gate-synced" 2>/dev/null)"
echo "   guest:"; ask 'for f in "$HOME/.creance-gate" "$HOME/.creance-wire"; do if [ -e "$f" ]; then echo "$(basename "$f"): mode $(stat -c %a "$f"), $(wc -l < "$f") lines, first word $(head -1 "$f" | cut -d= -f1 | cut -c1-12)"; else echo "$(basename "$f"): absent"; fi; done' | sed 's/^/      /'

echo "== G. the desktop page over the new connection — AFTER"
start_serve "$AFTER" || { echo "serve (after) did not come up"; exit 1; }
t0=$(date +%s)
echo "   desktop/open: $(post /api/desktop/open '{}' | cut -c1-120) in $(( $(date +%s) - t0 ))s"
$PY -I "$E/ws-peek.py" $PORT "$(cat "$TOK")" /api/desktop-ws 8 | sed 's/^/      /'
echo "   desktop/close: $(post /api/desktop/close '{}')"
stop_serve

echo "== E. the panel's own installers, on this network — AFTER"
for id in claude-code kiro opencode goose; do
  start_serve "$AFTER" || { echo "serve (after) did not come up"; exit 1; }
  t0=$(date +%s)
  answer=$(curl -s -m 420 -X POST -H 'content-type: application/json' -H "x-creance-token: $(cat "$TOK")" -d "{\"id\":\"$id\"}" "http://127.0.0.1:$PORT/api/agents/install")
  echo "   install $id rc=$? in $(( $(date +%s) - t0 ))s: $(printf '%s' "$answer" | cut -c1-260)"
  echo "   detect afterwards: $(post /api/agents/detect "{\"id\":\"$id\"}")"
  echo "   where:"; ask 'ls -l "$HOME/.local/bin" "$HOME/.opencode/bin" 2>/dev/null | grep -v ":" | cut -c1-140' | sed 's/^/      /' 
  case "$answer" in *'"ok":true'*)
    echo "   terminal $id --version:"; term "$id" '--version' 10 | sed 's/^/      /' ;;
  esac
  stop_serve
done
close_gate
echo "== done $(date '+%H:%M:%S')"
} > "$LOG" 2>&1
# Redaction, at the end of the script (zsh chokes on the pattern in a function).
$PY -I - "$LOG" <<'REDACT'
import re, sys
p = sys.argv[1]
t = open(p, encoding="utf-8", errors="replace").read()
t = re.sub(r"(?<![\d.])(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})(?![\d.])",
           lambda m: m.group(1) if m.group(1).startswith("127.") else "<ip>", t)
t = re.sub(r"session:[0-9a-fA-F-]+@", "session:<redacted>@", t)
open(p, "w", encoding="utf-8").write(t)
REDACT
cat "$LOG"
