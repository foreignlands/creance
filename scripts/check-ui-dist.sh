#!/bin/sh
# ui/dist freshness gate: the committed artifacts must match what the
# committed sources produce. Run locally, in night review, and in hosted CI.
# Needs node on PATH.
set -eu
cd "$(dirname "$0")/../ui"
if ! command -v node >/dev/null 2>&1; then
  echo "check-ui-dist: node not on PATH — cannot verify freshness" >&2
  exit 2
fi
if [ ! -d node_modules ]; then
  echo "check-ui-dist: node_modules missing — run npm ci first" >&2
  exit 2
fi
# Keep a failed check read-only, including when the checkout has local edits.
scratch=$(mktemp -d "${TMPDIR:-/tmp}/creance-dist.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
trap 'exit 1' HUP INT TERM
BUILD_DEVKIT=0 ./node_modules/.bin/vite build --outDir "$scratch/dist" >/dev/null
node build-assets-rs.mjs "$scratch"
if ! diff -qr dist "$scratch/dist" || ! cmp ../crates/creance/src/ui_assets.rs "$scratch/ui_assets.rs"; then
  echo "check-ui-dist: stale assets, run (cd ui && npm run build) and include both outputs" >&2
  exit 1
fi
echo "check-ui-dist: ui/dist fresh"
