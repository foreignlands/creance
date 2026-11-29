#!/bin/sh
# ui/dist freshness gate: the committed artifacts must match what the
# committed sources produce. Run locally and in night review; the repo has
# no hosted CI (see docs/PRODUCT-PROMPT-0.10 §3.3). Needs node on PATH.
set -e
cd "$(dirname "$0")/../ui"
if ! command -v node >/dev/null 2>&1; then
  echo "check-ui-dist: node not on PATH — cannot verify freshness" >&2
  exit 2
fi
if [ ! -d node_modules ]; then
  echo "check-ui-dist: node_modules missing — run npm ci first" >&2
  exit 2
fi
npm run build >/dev/null 2>&1
cd ..
if [ -n "$(git status --porcelain ui/dist crates/creance/src/ui_assets.rs)" ]; then
  echo "check-ui-dist: FAIL — ui/dist or ui_assets.rs stale; commit regenerated artifacts" >&2
  git status --porcelain ui/dist crates/creance/src/ui_assets.rs >&2
  exit 1
fi
echo "check-ui-dist: ui/dist fresh"
