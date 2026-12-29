# Embedded inside the single-quoted first-boot leg. The caller owns a fresh
# private directory. Never expose an archive to its installer before hashing.
fetch_pinned() (
  limit=$(($(date +%s) + $1))
  url=$2
  pin=$3
  archive=$4
  [ -n "$pin" ] || exit 1
  trap "rm -f -- \"$archive.part\"" EXIT
  if [ -n "${seed:-}" ] && [ -f "$seed/$pin" ]; then
    cp "$seed/$pin" "$archive.part" || exit 1
    printf "%s  %s\n" "$pin" "$archive.part" | sha256sum -c - || exit 1
    mv "$archive.part" "$archive" || exit 1
    echo "verified seed $pin"
    exit 0
  fi
  [ -n "$url" ] || exit 1
  for attempt in 1 2 3 4 5; do
    remaining=$((limit - $(date +%s)))
    [ "$remaining" -gt 0 ] || exit 28
    if curl -q -fsSL --proto =https --proto-redir =https --connect-timeout 30 -m "$remaining" --speed-limit 1024 --speed-time 45 -C - -o "$archive.part" "$url"; then
      printf "%s  %s\n" "$pin" "$archive.part" | sha256sum -c - || exit 1
      mv "$archive.part" "$archive" || exit 1
      exit 0
    else
      rc=$?
    fi
    echo "attempt=$attempt curl=$rc"
    case "$rc" in
      6|7|16|18|28|35|52|55|56|92) ;;
      33) rm -f -- "$archive.part" || exit 1 ;;
      *) exit "$rc" ;;
    esac
    [ "$attempt" -lt 5 ] || exit "$rc"
    [ "$((limit - $(date +%s)))" -gt "$attempt" ] || exit 28
    sleep "$attempt"
  done
)
