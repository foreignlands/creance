#!/bin/sh
# Visual-regression gate for the design mock (macOS only: real WebKit).
# Re-shoots every screen via screenshot-wkwebview.sh and diffs each one
# against docs/design/baseline/. Fails when any screen moves more than
# MAX_RATIO of its pixels.
#   sh scripts/check-visual.sh            # check
#   sh scripts/check-visual.sh --update   # accept current shots as baseline
# Baselines are machine-specific (fonts/AA); refresh them on the machine
# that runs the gate, and only after the owner approved the screenshots.
set -eu
cd "$(dirname "$0")/.."
BASE=docs/design/baseline
CUR=/tmp/creance-visual/current
DIFF=/tmp/creance-visual/diff
# Same-machine renders are pixel-identical run to run (measured 0 px);
# a 12->20px panel radius change moves 126-2516 px (0.002-0.06%).
# 0.001% keeps that mutation red while leaving room for a stray AA pixel.
MAX_RATIO="${MAX_RATIO:-0.00001}"
rm -rf "$CUR" "$DIFF"; mkdir -p "$CUR" "$DIFF"
sh scripts/screenshot-wkwebview.sh "$CUR" >/dev/null
if [ "${1:-}" = "--update" ]; then
  rm -rf "$BASE"; mkdir -p "$BASE"; cp "$CUR"/*.png "$BASE"/
  echo "baseline updated: $(ls "$BASE" | wc -l | tr -d ' ') screens"; exit 0
fi
export CLANG_MODULE_CACHE_PATH=/tmp/clang-module-cache SWIFT_MODULE_CACHE_PATH=/tmp/swift-module-cache
mkdir -p "$CLANG_MODULE_CACHE_PATH" "$SWIFT_MODULE_CACHE_PATH"
xcrun swiftc -O -sdk "$(xcrun --sdk macosx --show-sdk-path)" -module-cache-path "$SWIFT_MODULE_CACHE_PATH" \
  scripts/visual-diff.swift -o /tmp/creance-visual-diff >/dev/null
fail=0
for b in "$BASE"/*.png; do
  n=$(basename "$b")
  if [ ! -f "$CUR/$n" ]; then echo "MISSING $n (screen removed from screenshot script?)"; fail=1; continue; fi
  if r=$(/tmp/creance-visual-diff "$b" "$CUR/$n" "$DIFF/$n" "$MAX_RATIO"); then
    echo "ok      $n  $r"
  else
    echo "CHANGED $n  $r  -> $DIFF/$n"; fail=1
  fi
done
for c in "$CUR"/*.png; do
  [ -f "$BASE/$(basename "$c")" ] || { echo "NEW     $(basename "$c") (no baseline; run --update after approval)"; fail=1; }
done
[ "$fail" = 0 ] && echo "check-visual: OK" || { echo "check-visual: FAIL (diffs in $DIFF)"; exit 1; }
