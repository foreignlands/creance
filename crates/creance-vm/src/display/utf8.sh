# X11 clients may drop Unicode keysyms even with xterm -u8 when the
# effective locale is C or missing. Keep working UTF-8 locales unchanged.
if [ "$(/usr/bin/locale charmap 2>/dev/null)" != UTF-8 ]; then
    export LC_ALL=C.UTF-8
fi
