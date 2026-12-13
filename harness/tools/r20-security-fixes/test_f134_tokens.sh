#!/bin/sh
# R20 round-3: F-134 fixed behavior — per-port serve tokens on one profile.
#
# Round-2 finding: a second `serve` on the same profile rewrote
# <profile>/serve-token; the first serve kept its in-memory token, so any
# CLI/script reading the file got 403 from the still-running first serve.
# Fixed behavior (316dd98): serve writes <profile>/serve-token-<port>; the
# legacy <profile>/serve-token is written only when absent.
#
# This script is self-contained: it starts serve A (PORT_A) and serve B
# (PORT_B) on the same scratch PROFILE, then restarts A to expose the residual
# legacy-file staleness (reported as RESIDUAL, not a failure of the spec).
#
# argv: BIN PORT_A PORT_B PROFILE_DIR
set -eu
BIN=$1
PORT_A=$2
PORT_B=$3
PROFILE=$4
TMP=$(mktemp -d /tmp/creance-r20-token.XXXXXX)
PID_A=
PID_A2=
PID_B=
FAIL=0
ok()  { printf 'PASS %s :: %s\n' "$1" "$2"; }
bad() { printf 'FAIL %s :: %s\n' "$1" "$2"; FAIL=1; }
res() { printf 'RESIDUAL %s :: %s\n' "$1" "$2"; }
cleanup() {
  for p in "$PID_B" "$PID_A2" "$PID_A"; do
    if [ -n "$p" ]; then kill "$p" 2>/dev/null || true; fi
  done
  sleep 0.2
  for p in "$PID_B" "$PID_A2" "$PID_A"; do
    if [ -n "$p" ]; then wait "$p" 2>/dev/null || true; fi
  done
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

start_serve() { # port logfile -> prints pid
  port=$1
  log=$2
  CREANCE_CONFIG="$PROFILE/config.json" nohup "$BIN" serve --port "$port" >"$log" 2>&1 &
  echo "$!"
}

wait_http() { # port
  port=$1
  i=0
  while [ "$i" -lt 100 ]; do
    code=$(curl -s -o /dev/null -w '%{http_code}' -H "Host: 127.0.0.1:$port" \
      "http://127.0.0.1:$port/api/status" 2>/dev/null || true)
    [ "$code" = "200" ] && return 0
    i=$((i + 1)); sleep 0.1
  done
  echo "serve on :$port failed to start" >&2
  return 1
}

wait_down() { # port
  port=$1
  i=0
  while [ "$i" -lt 100 ]; do
    code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 -H "Host: 127.0.0.1:$port" \
      "http://127.0.0.1:$port/api/status" 2>/dev/null || true)
    [ "$code" != "200" ] && return 0
    i=$((i + 1)); sleep 0.1
  done
  echo "serve on :$port did not stop" >&2
  return 1
}

page_token() { # port
  curl -s -H "Host: 127.0.0.1:$1" "http://127.0.0.1:$1/" |
    sed -n 's/.*<meta name="creance-token" content="\([0-9a-f]*\)">.*/\1/p'
}

post_result() { # port token
  curl -s -o /dev/null -w '%{http_code}' -X POST -H "Host: 127.0.0.1:$1" \
    -H "x-creance-token: $2" -H 'Content-Length: 2' -d '{}' \
    "http://127.0.0.1:$1/api/agents/detect"
}

short() { cut -c1-12; }

rm -rf "$PROFILE"
mkdir -p "$PROFILE"
PID_A=$(start_serve "$PORT_A" "$TMP/serve-a.log")
wait_http "$PORT_A"
echo "serve A pid=$PID_A on :$PORT_A"
TA_PAGE=$(page_token "$PORT_A")
TA_FILE=$(cat "$PROFILE/serve-token-$PORT_A" 2>/dev/null || true)
LEGACY1=$(cat "$PROFILE/serve-token" 2>/dev/null || true)
MODEFILE=$(stat -f '%Lp' "$PROFILE/serve-token-$PORT_A" 2>/dev/null || echo '?')
MODEDIR=$(stat -f '%Lp' "$PROFILE" 2>/dev/null || echo '?')

[ ${#TA_PAGE} -eq 48 ] && ok "serve A page token" "len=${#TA_PAGE} token=$(printf %s "$TA_PAGE" | short)…" ||
  bad "serve A page token" "len=${#TA_PAGE}"
[ "$TA_PAGE" = "$TA_FILE" ] && ok "serve-token-$PORT_A matches serve A page token" "token=$(printf %s "$TA_FILE" | short)…" ||
  bad "serve-token-$PORT_A" "file=${TA_FILE%"${TA_FILE#????????????}"}… page=${TA_PAGE%"${TA_PAGE#????????????}"}…"
[ "$LEGACY1" = "$TA_PAGE" ] && ok "legacy serve-token written for first serve" "token=$(printf %s "$LEGACY1" | short)…" ||
  bad "legacy serve-token" "legacy_len=${#LEGACY1}"
[ "$MODEFILE" = "600" ] && ok "token file mode" "600" || bad "token file mode" "$MODEFILE"
[ "$MODEDIR" = "700" ] && ok "profile dir mode" "700" || bad "profile dir mode" "$MODEDIR"

# ----- second serve on the same profile -----
PID_B=$(start_serve "$PORT_B" "$TMP/serve-b.log")
wait_http "$PORT_B"
echo "serve B pid=$PID_B on :$PORT_B"
TA_FILE2=$(cat "$PROFILE/serve-token-$PORT_A" 2>/dev/null || true)
TB_FILE=$(cat "$PROFILE/serve-token-$PORT_B" 2>/dev/null || true)
TB_PAGE=$(page_token "$PORT_B")
LEGACY2=$(cat "$PROFILE/serve-token" 2>/dev/null || true)
echo "tokens: serve-token-$PORT_A=$(printf %s "$TA_FILE2" | short)…  serve-token-$PORT_B=$(printf %s "$TB_FILE" | short)…  legacy=$(printf %s "$LEGACY2" | short)…"

[ ${#TB_FILE} -eq 48 ] && [ "$TB_FILE" != "$TA_FILE2" ] &&
  ok "second serve writes its own serve-token-$PORT_B" "distinct 48-hex token" ||
  bad "serve-token-$PORT_B" "len=${#TB_FILE}"
[ "$TB_FILE" = "$TB_PAGE" ] && ok "serve-token-$PORT_B matches serve B page token" "token=$(printf %s "$TB_PAGE" | short)…" ||
  bad "serve-token-$PORT_B vs page" "file_len=${#TB_FILE}"
[ "$TA_FILE2" = "$TA_FILE" ] && ok "first serve's serve-token-$PORT_A NOT clobbered" "unchanged" ||
  bad "serve-token-$PORT_A clobbered" "changed"
[ "$LEGACY2" = "$LEGACY1" ] && ok "legacy serve-token NOT clobbered by second serve" "unchanged" ||
  bad "legacy serve-token clobbered" "changed"

[ "$(post_result "$PORT_A" "$TA_FILE2")" != "403" ] &&
  ok "first serve accepts its per-port file token" "business response (not 403)" ||
  bad "first serve per-port token" "403"
[ "$(post_result "$PORT_A" "$TB_FILE")" = "403" ] &&
  ok "first serve rejects second serve's token" "403" ||
  bad "cross-serve token isolation" "not 403"
[ "$(post_result "$PORT_B" "$TB_FILE")" != "403" ] &&
  ok "second serve accepts its per-port file token" "business response (not 403)" ||
  bad "second serve per-port token" "403"
[ "$(post_result "$PORT_B" "$TA_FILE2")" = "403" ] &&
  ok "second serve rejects first serve's token" "403" ||
  bad "cross-serve token isolation (reverse)" "not 403"

# ----- second serve exits: legacy file must still be the first token -----
kill "$PID_B" 2>/dev/null || true
wait "$PID_B" 2>/dev/null || true
PID_B=
wait_down "$PORT_B"
LEGACY3=$(cat "$PROFILE/serve-token" 2>/dev/null || true)
[ "$LEGACY3" = "$LEGACY1" ] && ok "legacy token unchanged after second serve exits" "still=$(printf %s "$LEGACY3" | short)…" ||
  bad "legacy token after second serve exit" "changed"
[ "$(post_result "$PORT_A" "$LEGACY3")" != "403" ] &&
  ok "first serve still accepts the legacy file token (fresh profile: legacy == token A)" "business response" ||
  bad "legacy token still valid for first serve" "403"
if [ -f "$PROFILE/serve-token-$PORT_B" ] && [ "$(cat "$PROFILE/serve-token-$PORT_B" 2>/dev/null)" = "$TB_FILE" ]; then
  res "per-port token file persists after serve exit" \
      "serve-token-$PORT_B left on disk (0600) for every port ever used; no cleanup"
else
  bad "per-port token file after exit" "unexpectedly removed/changed"
fi

# ----- residual: restart serve A; per-port file rotates, legacy freezes -----
kill "$PID_A" 2>/dev/null || true
wait "$PID_A" 2>/dev/null || true
PID_A=
wait_down "$PORT_A"
PID_A2=$(start_serve "$PORT_A" "$TMP/serve-a2.log")
wait_http "$PORT_A"
TA_FILE3=$(cat "$PROFILE/serve-token-$PORT_A" 2>/dev/null || true)
LEGACY4=$(cat "$PROFILE/serve-token" 2>/dev/null || true)
[ ${#TA_FILE3} -eq 48 ] && [ "$TA_FILE3" != "$TA_FILE2" ] &&
  ok "per-port file rotates on serve restart" "new token=$(printf %s "$TA_FILE3" | short)…" ||
  bad "per-port file rotation" "unchanged"
[ "$LEGACY4" = "$LEGACY1" ] &&
  res "legacy serve-token frozen at first-ever token" \
      "legacy=$(printf %s "$LEGACY4" | short)… vs live per-port=$(printf %s "$TA_FILE3" | short)…" ||
  bad "legacy token not clobbered on restart" "changed"
[ "$(post_result "$PORT_A" "$LEGACY4")" = "403" ] &&
  res "stale legacy file token 403s against the live serve" \
      "legacy file is no longer a usable credential after restart" ||
  bad "stale legacy token unexpectedly accepted" "not 403"
[ "$(post_result "$PORT_A" "$TA_FILE3")" != "403" ] &&
  ok "live per-port file token works after restart" "business response" ||
  bad "live per-port token after restart" "403"

echo
if [ "$FAIL" = 0 ]; then
  echo "SUMMARY: all F-134 checks passed (3 RESIDUAL lines: stale files, frozen legacy, stale legacy 403)"
else
  echo "SUMMARY: F-134 FAILURES present"
fi
exit "$FAIL"
