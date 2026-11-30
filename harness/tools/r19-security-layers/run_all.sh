#!/bin/sh
# R19 — 2026-11-30 round-2 night audit runtime probes for the three-layer
# security work on main @ ecea357 (layers 9f6d8ba / 7f1569f / ecea357).
#
# NO Lima VM, NO owner profile, NO network: every server runs against a
# scratch profile under mktemp; the desktop bridge test fakes Limactl/ssh so
# no VM or Xvnc is needed. Ports 5173/5174 mirror the shipped default so the
# DNS-rebinding claim is tested against the real default port.
#
# Usage:
#   BIN=/tmp/creance-r2-target/debug/creance \
#   OLD_BIN=/tmp/creance-old-target/debug/creance \
#   sh run_all.sh [OUTDIR]
#
# BIN must be built from pinned commit ecea357 (`git archive ecea357` +
# `cargo build -p creance`); OLD_BIN is optional and, when given, must be
# built from 5d9b129 for the pre-layer-1 regression comparison.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${1:-"$HERE/evidence"}
: "${BIN:?set BIN to the creance binary built from ecea357}"
OLD_BIN=${OLD_BIN:-}
PORT=${PORT:-5173}
PORT2=${PORT2:-5174}
OLDPORT=${OLDPORT:-5181}
ROOT=$(mktemp -d /tmp/creance-r19.XXXXXX)
mkdir -p "$OUT" "$ROOT/p1" "$ROOT/p2"
S1=
S2=
cleanup() {
  if [ -n "$S1" ]; then kill "$S1" 2>/dev/null || true; fi
  if [ -n "$S2" ]; then kill "$S2" 2>/dev/null || true; fi
  sleep 0.2
  rm -rf "$ROOT"
}
trap cleanup EXIT INT TERM

say() { echo "### $*"; }

start_serve() { # bin port profile env-prefix logfile
  bin=$1; port=$2; prof=$3; log=$4
  CREANCE_CONFIG="$prof/config.json" nohup "$bin" serve --port "$port" >"$log" 2>&1 &
  echo $!
}

wait_http() { # port
  port=$1; i=0
  while [ "$i" -lt 100 ]; do
    code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: 127.0.0.1:$port" "http://127.0.0.1:$port/api/status" 2>/dev/null || true)
    if [ "$code" = "200" ]; then return 0; fi
    i=$((i + 1)); sleep 0.1
  done
  return 1
}

{
  say "provenance"
  echo "BIN=$BIN sha256=$(shasum -a 256 "$BIN" | cut -d' ' -f1)"
  echo "BIN token-gate marker count=$(strings "$BIN" | grep -c 'missing or invalid mutation token' || true) (1 = layer 1 present)"
  echo "BIN CSP marker count=$(strings "$BIN" | grep -c 'frame-ancestors' || true) (1 = layer 3 present)"
  echo "host=$(uname -s)/$(uname -m) rustc=$(rustc --version 2>/dev/null || echo n/a)"
  echo "ports: serve1=$PORT serve2=$PORT2 old=$OLDPORT"
  echo
} | tee "$OUT/evidence-provenance.txt"
echo

say "start serve1 (pinned binary, scratch profile)"
S1=$(start_serve "$BIN" "$PORT" "$ROOT/p1" "$ROOT/serve1.log")
wait_http "$PORT" || { echo "serve1 failed to start"; cat "$ROOT/serve1.log"; exit 1; }
echo "serve1 pid=$S1"
{ echo "### serve1 startup log"; cat "$ROOT/serve1.log"; } | tee -a "$OUT/evidence-provenance.txt"
echo

say "A. DNS-rebinding: read token with attacker Host, then POST with attacker Host+Origin"
python3 "$HERE/test_dns_rebind.py" "$PORT" | tee "$OUT/evidence-dns-rebind.txt"
echo

say "B. WS gate: terminal + desktop-ws token/Origin (host-level handshake)"
python3 "$HERE/test_ws_gate.py" "$PORT" | tee "$OUT/evidence-ws-gate.txt"
echo

say "C. token hygiene / pre-auth body / 64-slot exhaustion"
python3 "$HERE/test_token_hygiene.py" "$PORT" "$ROOT/p1" "$ROOT/serve1.log" | tee "$OUT/evidence-token-hygiene.txt"
echo

say "D. security headers + CSP + static surface matrix"
sh "$HERE/test_headers.sh" "$PORT" | tee "$OUT/evidence-headers.txt"
echo

say "E. real-browser handshake trace (headless Chrome netlog)"
sh "$HERE/test_browser_netlog.sh" "$PORT" "$ROOT" | tee "$OUT/evidence-browser-netlog.txt"
echo

say "F. second serve on the same profile overwrites <profile>/serve-token"
sh "$HERE/test_token_overwrite.sh" "$BIN" "$PORT" "$PORT2" "$ROOT/p1" | tee "$OUT/evidence-token-overwrite.txt"
echo

say "G. desktop bridge data path against a fake ssh/RFB server (no VM, no Xvnc)"
sh "$HERE/test_bridge_ws.sh" "$BIN" "$PORT2" "$ROOT" | tee "$OUT/evidence-bridge-fake-ssh.txt"
echo

if [ -n "$OLD_BIN" ]; then
  say "H. regression: pre-layer-1 binary 5d9b129 vs the DNS-rebind request"
  sh "$HERE/test_regression_old.sh" "$OLD_BIN" "$OLDPORT" "$ROOT" | tee "$OUT/evidence-regression-old.txt"
  echo
else
  say "H. skipped (OLD_BIN not set)"
fi

say "done; evidence in $OUT"
ls -l "$OUT"
