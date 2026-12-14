#!/bin/sh
# Round-9 mutation runner: applies ONE mutation to a scratch copy of the
# PINNED worktree (git archive of audit/2026-12-15-r9 = f1da8a1 code), runs
# the targeted gate/probe/tunnel tests under an alarm, writes the raw output.
# Usage: sh runs-r9.sh <variant>   clean | c1 c3 c4 c7 c8 c9 c12 x1 x2 x3 | w1 w2 | s1 s2
set -eu
REPO=${REPO:-/Users/shenyiyu/Documents/devin/creance-audit}
WS=/tmp/r9-mut/ws
HERE=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=/tmp/r9-mut/target


variant=${1:?usage: runs-r9.sh <variant>}
rm -rf "$WS"; mkdir -p "$WS"
( cd "$REPO" && git archive HEAD crates Cargo.toml Cargo.lock ) | tar -x -C "$WS"
# A copy keeps the old mtimes; cargo would take the copy for the last build.
find "$WS/crates" -name '*.rs' -exec touch {} +
: > "$HERE/evidence/r9-$variant.out"
/usr/bin/python3 -I "$HERE/mutate-r9.py" "$variant" "$WS" 2>> "$HERE/evidence/r9-$variant.out"
cd "$WS"
PROBE='gate::probe::tests::'
GATE='gate::tests::missing_guest_route gate::tests::repairs_spent gate::tests::one_squeezed gate::tests::a_dead_tunnel gate::tests::a_verdict_of_a_closed gate::tests::wire_verdict_source_pins gate::tests::watchdog_fuse_source_pins gate::tests::missing_material_in_the_guest'
TUNNEL='tunnel::tests::stop_now_ends'
ask() { # $1 crate, $2 tests
  sh "$HERE/under-alarm.sh" 900 cargo test -p "$1" --lib -- $2 >> "$HERE/evidence/r9-$variant.out" 2>&1 || true
}
case "$variant" in
  clean) ask creance-gate "$PROBE $GATE"; ask creance-vm "$TUNNEL" ;;
  c*|x*) ask creance-gate "$PROBE $GATE" ;;
  w*)    ask creance-gate "$GATE" ;;
  s*)    ask creance-vm "$TUNNEL" ;;
esac
