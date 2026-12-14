#!/bin/sh
# How long `creance up` takes when the guest never takes the control
# material. The landing script writes the file and reads it back; a FIFO
# with no reader in its place makes the write block. Nothing here is a
# stand-in for the product: the guest's own session user can leave such a
# file. The gate stays closed throughout. The file is taken out again at
# the end, whichever way `up` went.
#   usage: sh fifo-timing.sh <binary> <label>
set -u
B=$1
LABEL=$2
S=/tmp/creance-j1-1213
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
E=$S/evidence
LOG=$E/fifo-timing-$LABEL.log
fresh() { ssh -F "$LIMA_HOME/$INST/ssh.config" -o ControlMaster=no -o ControlPath=none "lima-$INST" "$@" 2>&1; }
ask() { printf '%s\n' "$1" | fresh sh -s; }
daemons() { ps -axo pid=,ppid=,command= | LC_ALL=C awk '$4 == "gate-daemon" && $3 ~ /creance/ { n++ } END { print n + 0 }'; }
clean() {
  "$B" gate-close > /dev/null 2>&1
  i=0
  while [ "$(daemons)" != "0" ] && [ $i -lt 360 ]; do sleep 0.5; i=$((i + 1)); done
  ask 'rm -f "$HOME/.creance-gate"' > /dev/null
  echo "   start: gate daemons $(daemons); guest's .creance-gate: $(ask 'if [ -e "$HOME/.creance-gate" ]; then echo present; else echo absent; fi')"
}
{
echo "== $LABEL — $(basename "$B") — $(date +%T)"
clean
echo "   up, nothing in the way:"
t0=$(date +%s)
"$B" up > "$E/.up.txt" 2>&1
echo "      up rc=$? in $(( $(date +%s) - t0 ))s"
rm -f "$E/.up.txt"
clean
echo "   up, a FIFO with no reader in place of ~/.creance-gate:"
ask 'mkfifo "$HOME/.creance-gate" && echo "      planted: $(ls -l "$HOME/.creance-gate" | cut -c1-11)"'
t0=$(date +%s)
"$B" up > "$E/.up.txt" 2>&1
rc=$?
echo "      up rc=$rc in $(( $(date +%s) - t0 ))s"
grep -E 'Environment is up|未安装|警告' "$E/.up.txt" | cut -c1-120 | sed 's/^/      it says: /'
rm -f "$E/.up.txt"
clean
echo "== done $(date +%T)"
} > "$LOG" 2>&1
cat "$LOG"
