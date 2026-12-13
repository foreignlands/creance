#!/bin/sh
# R20 round-3 night re-audit runtime probes for the 316dd98 security fixes.
#
# Everything is scratch-only and offline: no Lima VM, no ~/.creance, no
# launchd, no owner serve. Every `serve` runs with CREANCE_CONFIG pointing at a
# mktemp profile; the layer-2 bridge test fakes limactl/ssh (fake RFB 3.8 peer,
# no guest/Xvnc) and drives a real headless Chrome over CDP.
#
# Usage:
#   BIN=/path/to/creance sh run_all.sh [OUTDIR]
# BIN must be built from commit 316dd98:
#   git archive 316dd98 | tar -x -C /tmp/creance-r3
#   (cd /tmp/creance-r3 && cargo build -p creance)
#
# Ports (known/fixed so evidence is reproducible):
#   serve1 5193 (F-132/F-138), F-134 A 5194, F-134 B 5196,
#   bridge serve 5195, Chrome CDP 9333.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=${1:-"$HERE/evidence"}
: "${BIN:?set BIN to the creance binary built from 316dd98}"
PORT1=${PORT1:-5193}
F134_A=${F134_A:-5194}
F134_B=${F134_B:-5196}
PORT_WS=${PORT_WS:-5195}
CDP=${CDP:-9333}
CHROME=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
ROOT=$(mktemp -d /tmp/creance-r20.XXXXXX)
S1=
SWS=
cleanup() {
  [ -n "$S1" ] && kill "$S1" 2>/dev/null || true
  [ -n "$SWS" ] && kill "$SWS" 2>/dev/null || true
  # The CDP driver kills its own Chrome; this only catches a crashed driver.
  pkill -f "$ROOT/chrome-cdp-prof" 2>/dev/null || true
  sleep 0.2
  rm -rf "$ROOT"
}
trap cleanup EXIT INT TERM
mkdir -p "$OUT" "$ROOT/p1" "$ROOT/p3" "$ROOT/shim"

say() { echo "### $*"; }

start_serve() { # bin port profile logfile extra-env-prefix...
  bin=$1; port=$2; prof=$3; log=$4; shift 4
  env "$@" CREANCE_CONFIG="$prof/config.json" nohup "$bin" serve --port "$port" >"$log" 2>&1 &
  echo $!
}

wait_http() { # port
  port=$1; i=0
  while [ "$i" -lt 100 ]; do
    code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: 127.0.0.1:$port" \
      "http://127.0.0.1:$port/api/status" 2>/dev/null || true)
    if [ "$code" = "200" ]; then return 0; fi
    i=$((i + 1)); sleep 0.1
  done
  return 1
}

{
  say "provenance"
  echo "BIN=$BIN sha256=$(shasum -a 256 "$BIN" | cut -d' ' -f1)"
  echo "BIN size=$(wc -c <"$BIN" | tr -d ' ') bytes"
  echo "marker 'loopback Host required' count=$(strings "$BIN" | grep -c 'loopback Host required' || true) (expect >=1)"
  echo "marker 'serve-token-' count=$(strings "$BIN" | grep -c 'serve-token-' || true) (expect >=1)"
  echo "marker 'Cache-Control: no-store' count=$(strings "$BIN" | grep -c 'Cache-Control: no-store' || true) (expect 1)"
  echo "marker 'Sec-WebSocket-Protocol: binary' count=$(strings "$BIN" | grep -c 'Sec-WebSocket-Protocol: binary' || true) (expect 0)"
  echo "host=$(uname -s)/$(uname -m) rustc=$(rustc --version 2>/dev/null || echo n/a)"
  echo "chrome=$CHROME $( [ -x "$CHROME" ] && echo present || echo missing)"
  echo "ports: serve1=$PORT1 f134_a=$F134_A f134_b=$F134_B bridge_serve=$PORT_WS cdp=$CDP"
} | tee "$OUT/evidence-provenance.txt"
echo

say "start serve1 on :$PORT1 (scratch profile $ROOT/p1)"
S1=$(start_serve "$BIN" "$PORT1" "$ROOT/p1" "$ROOT/serve1.log")
wait_http "$PORT1" || { echo "serve1 failed to start"; cat "$ROOT/serve1.log"; exit 1; }
echo "serve1 pid=$S1"
{ echo "### serve1 startup log"; cat "$ROOT/serve1.log"; } | tee -a "$OUT/evidence-provenance.txt"
echo

say "A. F-132 Host/Origin gate (GET/POST/WS, DNS-rebinding shape vs loopback shapes)"
python3 "$HERE/test_f132_host_origin.py" "$PORT1" "$((PORT1 + 7))" | tee "$OUT/evidence-f132-host-origin.txt"
echo

say "B. F-138 layer-3 headers/CSP matrix on the fixed binary"
sh "$HERE/test_f138_headers.sh" "$PORT1" | tee "$OUT/evidence-f138-headers.txt"
echo

say "C. F-134 per-port serve tokens on one profile (self-contained two serves)"
sh "$HERE/test_f134_tokens.sh" "$BIN" "$F134_A" "$F134_B" "$ROOT/p4" |
  tee "$OUT/evidence-f134-tokens.txt"
echo

say "D. start bridge serve on :$PORT_WS with fake limactl + fake RFB ssh shims"
: >"$ROOT/fake-ssh.log"
: >"$ROOT/instfile.txt"
cat >"$ROOT/shim/limactl" <<EOF
#!/bin/sh
# Fake \`limactl list --json\`: one running instance for the scratch profile.
echo "{\"name\":\"\$(cat "$ROOT/instfile.txt" 2>/dev/null)\",\"sshLocalPort\":65530}"
EOF
cat >"$ROOT/shim/ssh" <<EOF
#!/bin/sh
exec python3 "$HERE/fake_rfb_peer.py" "\$@"
EOF
chmod +x "$ROOT/shim/limactl" "$ROOT/shim/ssh"
SWS=$(start_serve "$BIN" "$PORT_WS" "$ROOT/p3" "$ROOT/serve-ws.log" \
  "PATH=$ROOT/shim:$PATH" "R20_SSH_LOG=$ROOT/fake-ssh.log")
wait_http "$PORT_WS" || { echo "bridge serve failed to start"; cat "$ROOT/serve-ws.log"; exit 1; }
INST=$(curl -s -H "Host: 127.0.0.1:$PORT_WS" "http://127.0.0.1:$PORT_WS/api/status" |
  sed -n 's/.*"instance":"\([^"]*\)".*/\1/p')
printf '%s\n' "$INST" >"$ROOT/instfile.txt"
echo "bridge serve pid=$SWS instance=$INST"
echo

say "E. F-133 fixed handshake + bridge data path against the fake RFB peer"
python3 "$HERE/test_f133_ws.py" "$PORT_WS" "$ROOT/fake-ssh.log" |
  tee "$OUT/evidence-f133-ws.txt"
echo

say "F. F-133 real headless Chrome (CDP): desktop.html handshake, no subprotocol, no 1006"
: >"$ROOT/fake-ssh.log"
if [ -x "$CHROME" ]; then
  node "$HERE/test_f133_browser.mjs" "$PORT_WS" "$CDP" "$CHROME" \
    "$ROOT/chrome-cdp-prof" "$OUT/evidence-f133-browser.json" "$ROOT/fake-ssh.log" |
    tee "$OUT/evidence-f133-browser.txt" || true
  { echo "### fake RFB peer log (real Rust bridge -> fake ssh -W -> RFB 3.8)";
    cat "$ROOT/fake-ssh.log"; } >"$OUT/evidence-f133-browser-fake-ssh-log.txt"
else
  echo "SKIP: no headless Chrome at $CHROME" | tee "$OUT/evidence-f133-browser.txt"
fi
echo

say "done; evidence in $OUT"
ls -l "$OUT"
