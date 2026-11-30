#!/bin/sh
# R19: security headers / CSP / static-surface matrix on serve @ ecea357.
# argv: PORT
set -eu
PORT=${1:-5173}
H="127.0.0.1:$PORT"
U="http://127.0.0.1:$PORT"
TMP=$(mktemp -d /tmp/creance-r19-headers.XXXXXX)
trap 'rm -rf "$TMP"' EXIT
FAIL=0
ok() { printf 'PASS %s :: %s\n' "$1" "$2"; }
bad() { printf 'FAIL %s :: %s\n' "$1" "$2"; FAIL=1; }

fetch() { # name path
  name=$1; path=$2
  curl -s -D "$TMP/$name.h" -o "$TMP/$name.b" -H "Host: $H" "$U$path" || true
  echo "--- $name: GET $path"
  sed -n '1,20p' "$TMP/$name.h"
}
has() { grep -qi "$2" "$TMP/$1.h"; }

fetch html /
fetch desktop /desktop.html
fetch next /next.html
fetch js /assets/main-DCR5sVAm.js
fetch css /assets/main-Bgi9uvWI.css
fetch json /api/status
fetch nf /api/nope
fetch dk /dev-kit.html
fetch query "/index.html?x=1"
echo "--- HEAD /"
curl -s -o /dev/null -D "$TMP/head.h" -I -X HEAD -H "Host: $H" "$U/" || true
sed -n '1,20p' "$TMP/head.h"

echo
if has html "content-security-policy" && has html "frame-ancestors 'self'" && has html "unsafe-inline"; then
  ok "html CSP" "CSP present with frame-ancestors 'self' and transitional 'unsafe-inline'"
else bad "html CSP" "missing CSP/frame-ancestors/unsafe-inline"; fi
if has html "x-content-type-options: nosniff" && has html "referrer-policy: no-referrer"; then
  ok "html nosniff/referrer" "present"
else bad "html nosniff/referrer" "missing"; fi
if has html "x-frame-options"; then bad "X-Frame-Options" "present (unexpected)"; else
  ok "X-Frame-Options" "absent — clickjacking covered by CSP frame-ancestors only"; fi
if has html "cache-control"; then ok "Cache-Control html" "present"; else
  echo "WARN Cache-Control html :: absent — token-bearing HTML has no no-store/cache policy (F-138 residual)"; fi

for p in desktop next; do
  if has "$p" "content-security-policy"; then ok "$p CSP" "present"; else bad "$p CSP" "absent"; fi
done
if has js "content-security-policy"; then bad "js CSP" "CSP on JS asset"; else
  ok "js CSP" "no CSP on JS (correct)"; fi
if has js "x-content-type-options: nosniff" && has css "x-content-type-options: nosniff"; then
  ok "static nosniff" "JS/CSS carry nosniff"; else bad "static nosniff" "missing"; fi
if has json "content-security-policy"; then bad "json CSP" "CSP on JSON"; else
  ok "json CSP" "no CSP on JSON (correct)"; fi
if has json "x-content-type-options: nosniff" && has json "referrer-policy: no-referrer"; then
  ok "json nosniff/referrer" "present"; else bad "json nosniff/referrer" "missing"; fi

code() { sed -n '1p' "$TMP/$1.h" | cut -d' ' -f2; }
[ "$(code dk)" = "404" ] && ok "dev-kit.html" "404 in production" || bad "dev-kit.html" "status=$(code dk)"
[ "$(code query)" = "404" ] && ok "query string path" "/index.html?x=1 -> 404 (query not stripped; F-128 residual)" || bad "query string path" "status=$(code query)"
[ "$(code nf)" = "404" ] && ok "unknown api" "404 JSON" || bad "unknown api" "status=$(code nf)"
[ "$(code head)" = "404" ] && ok "HEAD /" "404 JSON (HEAD not routed; F-128 residual)" || bad "HEAD /" "status=$(code head)"
[ "$(code next)" = "200" ] && ok "next.html production" "200 — half-finished page still served (F-128 residual)" || bad "next.html production" "status=$(code next)"

# token scope: only HTML carries the injected token
TOKEN=$(grep -o 'creance-token" content="[0-9a-f]*' "$TMP/html.b" | head -1 | sed 's/.*content="//')
if [ -n "${TOKEN:-}" ]; then
  ok "token injected into HTML" "len=${#TOKEN}"
  if grep -q "$TOKEN" "$TMP/js.b" "$TMP/css.b" 2>/dev/null; then
    bad "token scope" "token found in JS/CSS"
  else ok "token scope" "token absent from JS/CSS payloads"; fi
else bad "token injected into HTML" "meta token missing"; fi

# Host is not validated for reads either
curl -s -D "$TMP/rebind.h" -o "$TMP/rebind.b" -H "Host: rebind.evil:$PORT" "$U/" || true
if sed -n '1p' "$TMP/rebind.h" | grep -q ' 200' && grep -q 'creance-token' "$TMP/rebind.b"; then
  ok "Host validation" "GET / with Host: rebind.evil:$PORT returns HTML+token"
else bad "Host validation" "unexpected rebind read result"; fi

echo
if [ "$FAIL" = 0 ]; then echo "SUMMARY: all header checks passed"; else echo "SUMMARY: FAILURES present"; fi
exit "$FAIL"
