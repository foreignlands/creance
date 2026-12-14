#!/bin/sh
# How long the gate daemon takes to go after gate-close, measured with the
# daemon counted by its executable (a `pgrep -f` pattern also matches any
# shell whose command text quotes it). The gate is never opened here: `up`
# raises the daemon with the gate closed.
#   usage: sh close-timing.sh <binary> <label>
set -u
B=$1
LABEL=$2
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
E=$S/evidence
# `comm` is cut to 16 characters on macOS, so match on the executable
# path and the first argument from `command=`, not on the name column.
daemons() { ps -axo pid=,ppid=,command= | LC_ALL=C awk '$4 == "gate-daemon" && $3 ~ /creance/ { n++ } END { print n + 0 }'; }
{
echo "== $LABEL — $(basename "$B") — $(date +%T)"
"$B" up > "$E/.up-ct.txt" 2>&1
echo "   up rc=$?; daemons: $(daemons)"
rm -f "$E/.up-ct.txt"
sleep 5
t0=$(date +%s)
"$B" gate-close > "$E/.close-ct.txt" 2>&1
rc=$?
i=0
while [ "$(daemons)" != "0" ] && [ $i -lt 240 ]; do sleep 0.25 2>/dev/null || sleep 1; i=$((i + 1)); done
echo "   gate-close rc=$rc ($(( $(date +%s) - t0 ))s to answer); daemons left: $(daemons) after about $((i / 4))s"
rm -f "$E/.close-ct.txt"
} 2>&1 | tee "$E/close-timing-$LABEL.log"
