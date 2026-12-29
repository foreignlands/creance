state=missing
can_update=yes
fingerprint=absent
if [ -z "$display_program" ] || [ -L "$display_program" ]; then
    state=unavailable
    can_update=no
elif [ -f "$display_program" ] && [ -x "$display_program" ]; then
    fingerprint=$(/usr/bin/sha256sum <"$display_program") || exit 1
    reported=$(/usr/bin/timeout 3 "$display_program" --revision </dev/null 2>/dev/null || true)
    if /usr/bin/timeout 5 "$display_program" --check </dev/null >/dev/null 2>&1; then
        if [ "$reported" = "display-@SOURCE_REVISION@" ]; then
            state=current
            can_update=no
        else
            state=outdated
        fi
    else
        state=unavailable
    fi
    if [ "$display_program" = "$display_local" ] && ! [[ "$reported" =~ ^display-[a-f0-9]{64}$ ]]; then
        state=unavailable
        can_update=no
    fi
elif [ -e "$display_program" ]; then
    state=unavailable
    can_update=no
fi
if [ "$can_update" = yes ]; then
    for file in /usr/bin/{stat,gcc,mktemp,flock,mv,chmod,rm,mkdir,cat}; do
        [ -x "$file" ] || can_update=no
    done
    for header in /usr/include/X11/extensions/{Xdamage,Xfixes,XTest,XShm}.h; do
        [ -r "$header" ] || can_update=no
    done
    compgen -G '/usr/include/*/libavcodec/avcodec.h' >/dev/null || can_update=no
    [[ "$HOME" = /* && -w "$HOME" && $EUID != 0 ]] || can_update=no
    if [ -e "$display_home" ] && ! [[ -d "$display_home" && -O "$display_home" && -w "$display_home" ]]; then
        can_update=no
    fi
fi
read -r boot </proc/sys/kernel/random/boot_id || exit 1
revision=$(printf '%s\n' "$boot" "$display_program" "$fingerprint" "$state" "$can_update" "@SOURCE_REVISION@" | /usr/bin/sha256sum)
revision=${revision%% *}
