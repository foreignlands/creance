set -eu
umask 077
[ "$EUID" != 0 ] && [[ "$HOME" = /* ]] || exit 1
check_target() {
@SELECT@
@INSPECT@
    [ "$can_update" = yes ] && [ "$revision" = "@OBSERVED@" ] || exit 1
}
check_target
if [ ! -d "$display_home" ]; then /usr/bin/mkdir -m 700 -- "$display_home"; fi
exec 9<"$display_home"
/usr/bin/flock -n 9 || exit 1
check_target
work=$(/usr/bin/mktemp -d "$display_home/.build.XXXXXXXX")
trap '/usr/bin/rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
cd "$work"
export TMPDIR="$work"
@COMPILE@
/usr/bin/chmod 0700 helper
/usr/bin/timeout 5 ./helper --check
[ "$(./helper --revision)" = "display-@SOURCE_REVISION@" ]
# Publish the digest receipt first. It cannot select a partial helper or
# invalidate an older one, even if the connection drops before the rename.
digest=$(/usr/bin/sha256sum <helper)
: > receipt
/usr/bin/mv -fT -- receipt "$display_home/.verified-${digest%% *}"
check_target
/usr/bin/mv -fT -- helper "$display_local"
echo published
