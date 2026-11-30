#!/bin/sh
# R20 round-3: layer-3 header/CSP matrix on the fixed binary, plus the F-132
# read-side cross-check. Derived from r19-security-layers/test_headers.sh; the
# Cache-Control expectation flips from "absent residual" to "HTML no-store".
# Residual F-138 items are reported as RESIDUAL, not failures:
#   - CSP still needs 'unsafe-inline' for the legacy inline UI
#   - next.html is still served in production
#   - /index.html?x=1 and HEAD / still 404
#   - the Tauri CSP is a no-op for the external window (checked statically in
#     the round-3 report; not testable without a GUI run)
# argv: PORT
set -eu
PORT=${1:-5193}
H="127.0.0.1:$PORT"
U="http://127.0.0.1:$PORT"
TMP=$(mktemp -d /tmp/creance-r20-headers.XXXXXX)
trap 'rm -rf "$TMP"' EXIT
FAIL=0
ok()  { printf 'PASS %s :: %s\n' "$1" "$2"; }
bad() { printf 'FAIL %s :: %s\n' "$1" "$2"; FAIL=1; }
res() { printf 'RESIDUAL %s :: %s\n' "$1" "$2"; }

fetch() { # name path
  name=$1; path=$2
  curl -s -D "$TMP/$name.h" -o "$TMP/$name.b" -H "Host: $H" "$U$path" || true
}
has() { grep -qi "$2" "$TMP/$1.h"; }
code() { sed -n '1p' "$TMP/$1.h" | cut -d' ' -f2; }

fetch html /
fetch desktop /desktop.html
fetch next /next.html
fetch json /api/status
fetch nf /api/nope
fetch dk /dev-kit.html
fetch query "/index.html?x=1"

# Vite emits relative "./assets/..." URLs; normalise to a server-absolute path.
normalise() {
  case "$1" in
    ./*) printf '/%s\n' "${1#./}" ;;
    /*)  printf '%s\n' "$1" ;;
    ?*)  printf '/%s\n' "$1" ;;
  esac
}
JS=$(normalise "$(sed -n 's/.*src="\([^"]*assets\/[^"]*\.js\)".*/\1/p' "$TMP/html.b" | head -1)")
CSS=$(normalise "$(sed -n 's/.*href="\([^"]*assets\/[^"]*\.css\)".*/\1/p' "$TMP/html.b" | head -1)")
[ -n "$JS" ] && fetch js "$JS"
[ -n "$CSS" ] && fetch css "$CSS"

echo "--- GET / response headers"
sed -n '1,12p' "$TMP/html.h"

if has html "content-security-policy" && has html "frame-ancestors 'self'" &&
   has html "base-uri 'none'" && has html "form-action 'self'"; then
  ok "HTML CSP" "CSP present with frame-ancestors 'self', base-uri 'none', form-action 'self'"
else bad "HTML CSP" "missing core directives"; fi
if has html "unsafe-inline"; then
  res "CSP unsafe-inline" "still required by the legacy inline onclick/style UI (F-138 residual)"
else bad "CSP unsafe-inline" "unexpectedly gone — verify legacy UI still works before removing this warning"; fi
if has html "x-content-type-options: nosniff"; then ok "HTML nosniff" "present"; else bad "HTML nosniff" "missing"; fi
if has html "referrer-policy: no-referrer"; then ok "HTML Referrer-Policy" "present"; else bad "HTML Referrer-Policy" "missing"; fi
if grep -qi 'cache-control: *no-store' "$TMP/html.h"; then
  ok "HTML Cache-Control" "no-store present (round-2 F-138 residual fixed)"
else bad "HTML Cache-Control" "no-store missing"; fi
if has html "x-frame-options"; then res "X-Frame-Options" "present (unexpected; frame-ancestors already covers it)"; else
  ok "X-Frame-Options" "absent — clickjacking covered by CSP frame-ancestors"; fi

for p in desktop next; do
  if has "$p" "content-security-policy" && grep -qi 'cache-control: *no-store' "$TMP/$p.h"; then
    ok "$p HTML" "CSP + Cache-Control: no-store"
  else bad "$p HTML" "missing CSP or no-store"; fi
done

if [ -n "$JS" ]; then
  if has js "content-security-policy"; then bad "JS CSP" "CSP on JS asset"; else ok "JS CSP" "no CSP on JS (correct)"; fi
  if has js "x-content-type-options: nosniff"; then ok "JS nosniff" "present"; else bad "JS nosniff" "missing"; fi
else bad "JS asset" "could not discover main JS asset from index.html"; fi
if [ -n "$CSS" ]; then
  has css "x-content-type-options: nosniff" && ok "CSS nosniff" "present" || bad "CSS nosniff" "missing"
fi
if has json "content-security-policy"; then bad "JSON CSP" "CSP on JSON"; else ok "JSON CSP" "no CSP on JSON (correct)"; fi
if has json "x-content-type-options: nosniff" && has json "referrer-policy: no-referrer"; then
  ok "JSON nosniff/referrer" "present"
else bad "JSON nosniff/referrer" "missing"; fi

[ "$(code dk)" = "404" ] && ok "dev-kit.html" "404 in production" || bad "dev-kit.html" "status=$(code dk)"
[ "$(code nf)" = "404" ] && ok "unknown API" "404" || bad "unknown API" "status=$(code nf)"
[ "$(code query)" = "404" ] && res "/index.html?x=1" "still 404 (query not stripped; F-138 residual)" ||
  bad "/index.html?x=1" "status=$(code query)"
curl -s -o /dev/null -D "$TMP/head.h" -I -X HEAD -H "Host: $H" "$U/" || true
[ "$(code head)" = "404" ] && res "HEAD /" "still 404 (HEAD not routed; F-138 residual)" ||
  bad "HEAD /" "status=$(code head)"
[ "$(code next)" = "200" ] && res "next.html production" "still served 200 — half-finished page (F-138 residual)" ||
  bad "next.html production" "status=$(code next)"

# token scope: only HTML carries the injected token
TOKEN=$(grep -o 'creance-token" content="[0-9a-f]*' "$TMP/html.b" | head -1 | sed 's/.*content="//')
if [ -n "${TOKEN:-}" ]; then
  ok "token injected into HTML" "len=${#TOKEN}"
  if [ -n "$JS" ] && grep -q "$TOKEN" "$TMP/js.b" 2>/dev/null; then
    bad "token scope" "token found in JS payload"
  else ok "token scope" "token absent from JS/CSS payloads"; fi
else bad "token injected into HTML" "meta token missing"; fi

# F-132 cross-check: reads are Host-gated too
curl -s -D "$TMP/rebind.h" -o "$TMP/rebind.b" -H "Host: rebind.evil:$PORT" "$U/" || true
if [ "$(code rebind)" = "403" ] && ! grep -q 'creance-token' "$TMP/rebind.b"; then
  ok "Host gate on GET /" "Host: rebind.evil:$PORT -> 403, no token"
else bad "Host gate on GET /" "status=$(code rebind) token_leak=$(grep -c creance-token "$TMP/rebind.b" || true)"; fi

echo
if [ "$FAIL" = 0 ]; then
  echo "SUMMARY: fixed header checks passed; F-138 residuals listed above"
else
  echo "SUMMARY: FAILURES present"
fi
exit "$FAIL"
