bash -c '
# Keep retry state inside this invocation of the official installer. Its
# own digest checks and choice of release source still decide what installs.
readonly creance_work="$PWD"
curl() (
    https_get() {
        command curl -q --noproxy "*" --proto =https --proto-redir =https --connect-timeout 10 --max-time 30 "$@"
    }
    # Only intercept the file GETs in openai/codex scripts/install/install.sh.
    # Never append a second response to metadata written to stdout.
    if [[ $# == 8 && $1 == -fsSL && $2 == --connect-timeout && $4 == --max-time && $5 == 300 && $7 == -o && $8 != - ]]; then
        out=$8
        set -- "$1" "$2" "$3" "$6"
    elif [[ $# == 4 && $1 == -fsSL && $3 == -o && $4 != - ]]; then
        out=$4
        set -- "$1" "$2"
    else
        https_get "$@"
        return
    fi

    # A fallback URL can reuse the same destination. Its first request must
    # never resume bytes from another URL. The install lock owns work cleanup.
    part=$(mktemp "$creance_work/codex.XXXXXXXX") || return 1
    restarted=no
    for attempt in 1 2 3 4 5; do
        remaining=$((720 - SECONDS))
        ((remaining > 0)) || return 28
        if https_get "$@" --max-time "$((remaining < 300 ? remaining : 300))" -C - -o "$part"; then
            [[ ! -d "$out" ]] || return 1
            mv -- "$part" "$out"
            return
        else
            rc=$?
        fi
        case "$rc" in
            6|7|16|18|28|35|52|55|56|92) ;;
            33) [[ $restarted == no ]] || return "$rc"
                restarted=yes
                : > "$part" || return 1 ;;
            *) return "$rc" ;;
        esac
        ((attempt < 5)) || return "$rc"
        sleep "$attempt" || return 1
    done
)
source "$0"
' "$f"
