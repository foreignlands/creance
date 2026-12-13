#!/bin/sh
# R19 finding F-132 (regression evidence): the pre-layer-1 binary 5d9b129
# REJECTED a POST whose Origin was an attacker domain, because its CSRF rule
# was "Origin must be loopback". The layer-1 second gate (Origin == Host)
# accepts it when Host is attacker-controlled. Same request, both binaries.
# argv: OLD_BIN OLDPORT SCRATCH_DIR
set -eu
OLD_BIN=$1
PORT=$2
SCRATCH=$3
PROFILE=$SCRATCH/p3
mkdir -p "$PROFILE"
CREANCE_CONFIG="$PROFILE/config.json" nohup "$OLD_BIN" serve --port "$PORT" \
  >"$SCRATCH/serve-old.log" 2>&1 &
S=$!
cleanup() { kill "$S" 2>/dev/null || true; }
trap cleanup EXIT INT TERM
i=0
while [ "$i" -lt 100 ]; do
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: 127.0.0.1:$PORT" "http://127.0.0.1:$PORT/api/status" 2>/dev/null || true)
  [ "$code" = "200" ] && break
  i=$((i + 1)); sleep 0.1
done
echo "old binary: $OLD_BIN (5d9b129; no x-creance-token gate present: $(strings "$OLD_BIN" | grep -c 'missing or invalid mutation token' || true) marker strings)"
BODY='{"name":"old-probe","content":"proxies:\n  - name: R19-OLD\n    type: ss\n    server: 192.0.2.10\n    port: 8388\n    cipher: aes-128-gcm\n    password: x\n"}'
post() { # origin host -> status
  curl -s -o /dev/null -w '%{http_code}' -X POST -H "Host: $2" ${1:+-H "Origin: $1"} \
    -H "Content-Length: ${#BODY}" --data-binary "$BODY" "http://127.0.0.1:$PORT/api/proxy/import-paste"
}
echo "POST, Origin=http://rebind.evil:5173, Host=rebind.evil:5173 -> $(post 'http://rebind.evil:5173' 'rebind.evil:5173') (old rule: 403; layer-1 rule @ecea357: 200)"
echo "POST, Origin=http://127.0.0.1:6080 (other loopback port)         -> $(post 'http://127.0.0.1:6080' '127.0.0.1:5173')  (old rule: 200 = the F-123 hole)"
echo "POST, no Origin (curl/CLI), Host=127.0.0.1:5173                  -> $(post '' '127.0.0.1:5173')"
echo "GET / with Host: rebind.evil:5173                                 -> $(curl -s -o /dev/null -w '%{http_code}' -H 'Host: rebind.evil:5173' "http://127.0.0.1:$PORT/")"
