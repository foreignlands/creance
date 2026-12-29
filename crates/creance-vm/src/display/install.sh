umask 077
work=$(/usr/bin/mktemp -d /usr/local/bin/.creance-display.XXXXXXXX)
trap '/usr/bin/rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
cd "$work"
export TMPDIR="$work"
@COMPILE@
/usr/bin/chmod 0755 helper
/usr/bin/chmod 0711 "$work"
/usr/bin/timeout 5 /usr/bin/setpriv --reuid=65534 --regid=65534 --clear-groups --no-new-privs "$work/helper" --check
/usr/bin/mv -fT -- "$work/helper" /usr/local/bin/creance-display
