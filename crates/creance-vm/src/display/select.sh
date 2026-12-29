# Only the unprivileged session may select its own offline build. Its
# receipt prevents accidental substitution, not tampering by the same UID.
display_program=/usr/local/bin/creance-display
display_home=${HOME:-}/.creance-display
display_local=$display_home/creance-display
display_uid=$(/usr/bin/id -u || echo 0)
if [ -n "${HOME:-}" ] && [ "$display_uid" != 0 ]; then
    if [ -L "$display_home" ] || [ -L "$display_local" ]; then
        display_program=
    elif [ -e "$display_home" ]; then
        if [ ! -d "$display_home" ] || [ "$(/usr/bin/stat -c %u:%a "$display_home")" != "$display_uid:700" ]; then
            display_program=
        elif [ -e "$display_local" ]; then
            display_program=
            if [ -f "$display_local" ] && [ "$(/usr/bin/stat -c %u:%a "$display_local")" = "$display_uid:700" ] &&
                display_hash=$(/usr/bin/sha256sum <"$display_local"); then
                display_receipt=$display_home/.verified-${display_hash%% *}
                if [ ! -L "$display_receipt" ] && [ -f "$display_receipt" ] &&
                    [ "$(/usr/bin/stat -c %u:%a:%s "$display_receipt")" = "$display_uid:600:0" ]; then
                    display_program=$display_local
                fi
            fi
        fi
    fi
fi
