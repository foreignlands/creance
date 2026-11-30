#!/bin/sh
# R19 process-gate checks (findings F-138/F-129 status).
#
# Requires a pinned source copy (git archive ecea357) with ui/node_modules
# present; it does not modify that copy's committed sources except by running
# the UI build in place (dist/ui_assets are compared before/after).
#
# Usage: sh check.sh /tmp/creance-r2 [OUTFILE]
set -u
REPO=${1:?usage: check.sh <pinned-source-copy> [outfile]}
OUT=${2:-}
TMP=$(mktemp -d /tmp/creance-r19-gates.XXXXXX)
trap 'rm -rf "$TMP"' EXIT
{
  echo "=== pinned copy: $REPO ==="
  echo
  echo "=== cargo fmt --check ==="
  (cd "$REPO" && cargo fmt --check); echo "fmt rc=$?"
  echo
  echo "=== cargo test -p creance --test workbench ==="
  (cd "$REPO" && cargo test -p creance --test workbench 2>&1 | tail -6)
  echo "=== cargo test -p creance --lib serve:: (unit pins) ==="
  (cd "$REPO" && cargo test -p creance --lib -- serve:: 2>&1 | tail -4)
  echo "=== cargo test -p creance-gate (lease tests) ==="
  (cd "$REPO" && cargo test -p creance-gate 2>&1 | grep -E "test result" | tail -2)
  echo
  echo "=== ui tests: npm test (node and node_modules present) ==="
  (cd "$REPO/ui" && npm test 2>&1 | tail -12); echo "npm test rc=$?"
  echo
  echo "=== typecheck: npx tsc --noEmit (NOT wired into build or scripts/ci.sh) ==="
  (cd "$REPO/ui" && npx tsc --noEmit >"$TMP/tsc.out" 2>&1); tsc_rc=$?
  head -20 "$TMP/tsc.out"; echo "tsc rc=$tsc_rc (non-zero = typecheck red at this commit)"
  echo
  echo "=== ui/dist freshness: rebuild and diff against committed artifacts ==="
  cp -R "$REPO/ui/dist" "$TMP/dist-before"
  cp "$REPO/crates/creance/src/ui_assets.rs" "$TMP/ui_assets-before.rs"
  (cd "$REPO/ui" && npm run build >/dev/null 2>&1); echo "build rc=$?"
  if diff -r "$TMP/dist-before" "$REPO/ui/dist" >/dev/null; then echo "ui/dist: FRESH (rebuild byte-identical)"; else
    echo "ui/dist: STALE"; diff -r "$TMP/dist-before" "$REPO/ui/dist" | head -20; fi
  if diff "$TMP/ui_assets-before.rs" "$REPO/crates/creance/src/ui_assets.rs" >/dev/null; then
    echo "ui_assets.rs: FRESH"; else echo "ui_assets.rs: STALE"; fi
  echo
  echo "=== scripts/check-ui-dist.sh wired into CI? ==="
  if grep -q "check-ui-dist" "$REPO/scripts/ci.sh"; then echo "YES"; else echo "NO — freshness gate exists but ci.sh never calls it"; fi
  echo
  echo "=== scripts/ci.sh UI gate on a clean checkout (node present, node_modules absent) ==="
  mv "$REPO/ui/node_modules" "$TMP/node_modules"
  (cd "$REPO" && sh -c '
    if command -v node >/dev/null 2>&1 && [ -d ui/node_modules ]; then
      (cd ui && npx vitest run)
    else
      echo "node or ui/node_modules unavailable — ui tests skipped (install and run locally before pushing)"
    fi
    echo "ci.sh would continue and print OK"')
  mv "$TMP/node_modules" "$REPO/ui/node_modules"
  echo
  echo "=== tsc/typecheck references in build/test/CI ==="
  echo "package.json build script: $(cd "$REPO" && grep -o '"build": "[^"]*"' ui/package.json)"
  echo "ci.sh tsc references: $(grep -c 'tsc' "$REPO/scripts/ci.sh" 2>/dev/null || true)"
} | tee "$OUT" 2>&1
