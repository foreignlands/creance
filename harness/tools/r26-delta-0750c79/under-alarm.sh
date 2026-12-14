#!/bin/sh
# under-alarm.sh <seconds> <command...>
# Runs the command in a process group of its own and kills the whole group
# at the deadline, so a mutant that hangs a test cannot hang the suite or
# leave a stand-in behind.
secs=$1
shift
set -m 2>/dev/null || true
"$@" &
pid=$!
(
  sleep "$secs"
  kill -TERM -- "-$pid" 2>/dev/null
  sleep 5
  kill -KILL -- "-$pid" 2>/dev/null
) &
watcher=$!
wait "$pid"
rc=$?
kill "$watcher" 2>/dev/null
wait "$watcher" 2>/dev/null
exit $rc
