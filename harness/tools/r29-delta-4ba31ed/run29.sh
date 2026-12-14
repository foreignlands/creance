#!/bin/sh
# r29 mutation runner (independent of the r17 set). Usage: sh run29.sh <variant>
# variant = clean | n1..n12. Copies THIS worktree's crates (30ae400 code) to a
# scratch workspace, applies one mutation, runs the targeted tests with a
# 900s alarm. Output goes to a file first; the summary is written afterwards.
set -eu
REPO=/Users/shenyiyu/Documents/devin/creance-audit
WS=/tmp/r29-mut/ws
HERE=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=/tmp/r29-mut/target
variant=${1:?usage: run29.sh clean|n1..n12}
rm -rf "$WS"; mkdir -p "$WS"
cp -Rc "$REPO/crates" "$WS/crates"
cp "$REPO/Cargo.toml" "$REPO/Cargo.lock" "$WS/"
mkdir -p "$WS/ui"; cp -Rc "$REPO/ui/src" "$WS/ui/src"; cp -Rc "$REPO/ui/dist" "$WS/ui/dist"
# A copy keeps the old mtimes; cargo would take the copy for the last build.
find "$WS/crates" -name '*.rs' -exec touch {} +
: > "$HERE/r29-$variant.out"
/usr/bin/python3 -I "$HERE/mutate29.py" "$variant" "$WS" 2>> "$HERE/r29-$variant.out"
cd "$WS"
GATE='probe::tests::a_fault_that_keeps tests::a_squeezed_path_is_neither tests::wire_verdict_source_pins'
SERVE='serve::tests::'
ask() { # $1 crate, $2 tests
  sh "$HERE/under-alarm.sh" 900 cargo test -p "$1" --lib -- $2 >> "$HERE/r29-$variant.out" 2>&1 || true
}
case "$variant" in
  clean) ask creance "$SERVE"; ask creance-gate "$GATE" ;;
  n1|n2|n3|n4|n5|n6|n7) ask creance "$SERVE" ;;
  n8|n9|n10|n11|n12) ask creance-gate "$GATE" ;;
  *) echo "unknown variant $variant" >> "$HERE/r29-$variant.out"; exit 2 ;;
esac
