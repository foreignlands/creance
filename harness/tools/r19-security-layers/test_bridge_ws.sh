#!/bin/sh
# R19 layer-2 bridge data-path test WITHOUT a Lima VM or Xvnc.
# Fake `limactl list --json` + fake `ssh` (an RFB server on stdio) make the
# real Rust bridge reachable: browser WS -> /api/desktop-ws -> Rust bridge ->
# `ssh -W 127.0.0.1:5900` shim -> fake RFB greeting. Proves the WS<->stdio
# pump, no host listening port, and child cleanup; it does NOT prove a real
# guest can run Xvnc (see finding F-137).
# argv: BIN PORT SCRATCH_DIR
set -eu
BIN=$1
PORT=$2
SCRATCH=$3
PROFILE=$SCRATCH/p2
SHIM=$SCRATCH/shim
LOG=$SCRATCH/fake-ssh.log
INSTFILE=$SCRATCH/instance-name.txt
rm -rf "$PROFILE" "$SHIM"
mkdir -p "$PROFILE" "$SHIM"
cat >"$SHIM/limactl" <<EOF
#!/bin/bash
echo "{\"name\":\"\$(cat $INSTFILE)\",\"sshLocalPort\":65530,\"status\":\"Running\"}"
EOF
cat >"$SHIM/ssh" <<'EOF'
#!/usr/bin/env python3
import os
import sys
import time

args = sys.argv[1:]
log = open(os.environ["R19_SSH_LOG"], "ab", buffering=0)
log.write(("ARGS " + " ".join(args) + "\n").encode())
if "-W" in args:
    os.write(1, b"RFB 003.008\n")
    while True:
        d = os.read(0, 4096)
        if not d:
            break
        log.write(b"STDIN " + d + b"\n")
        os.write(1, d)
    log.write(b"EOF\n")
else:
    time.sleep(60)
EOF
chmod +x "$SHIM/limactl" "$SHIM/ssh"
rm -f "$LOG"
export R19_SSH_LOG="$LOG"
PATH="$SHIM:$PATH" R19_SSH_LOG="$LOG" CREANCE_CONFIG="$PROFILE/config.json" \
  nohup "$BIN" serve --port "$PORT" >"$SCRATCH/serve2.log" 2>&1 &
S2=$!
cleanup() { kill "$S2" 2>/dev/null || true; }
trap cleanup EXIT INT TERM
i=0
while [ "$i" -lt 100 ]; do
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: 127.0.0.1:$PORT" "http://127.0.0.1:$PORT/api/status" 2>/dev/null || true)
  [ "$code" = "200" ] && break
  i=$((i + 1)); sleep 0.1
done
curl -s -H "Host: 127.0.0.1:$PORT" "http://127.0.0.1:$PORT/api/status" |
  sed -n 's/.*"instance":"\([^"]*\)".*/\1/p' >"$INSTFILE"
echo "bridge serve pid=$S2 instance=$(cat "$INSTFILE")"
python3 "$(dirname "$0")/bridge_ws.py" "$PORT" "$S2"
