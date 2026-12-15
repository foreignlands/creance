#!/bin/sh
# Round 13 mutation runs on the pinned commit 6cea56c (audit's own workspace,
# NOT the main session's). Usage: sh runs30.sh <variant>   clean|m1|m2|m4|m9|m11|s1|s2|s3
# One workspace, one file mutated per variant, restored (revert) afterwards.
# "clean" runs the untouched workspace (the baseline the variants are red on).
set -eu
WS=${WS:-/tmp/creance-audit-r13/ws30}
HERE=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/tmp/creance-audit-r13/target30}
variant=${1:?usage: runs30.sh <variant>}
OUT=${OUT:-$HERE/r30-$variant.out}
: > "$OUT"
if [ "$variant" != "clean" ]; then
  /usr/bin/python3 -I "$HERE/mutate30.py" "$variant" "$WS" >> "$OUT" 2>&1
fi
cd "$WS"
cargo test -p creance --lib -- serve::tests:: api::tests:: >> "$OUT" 2>&1 || true
if [ "$variant" != "clean" ]; then
  /usr/bin/python3 -I "$HERE/mutate30.py" revert "$WS" >> "$OUT" 2>&1
fi
