#!/bin/sh
# Requires the guest X11/FFmpeg development packages plus xvfb and xauth.
# Exercise a private X server, never the session addressed by the user's DISPLAY.
set -eu
cd "$(dirname "$0")/../crates/creance-vm"
umask 077
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
ulimit -c 0
cc -std=gnu11 -O2 -Wall -Wextra -Werror src/display/display.c src/display/input.c \
    -o "$work/creance-display" -lXdamage -lXfixes -lXext -lXtst -lX11 -lavcodec -lavutil
env -i PATH=/usr/bin:/bin "$work/creance-display" --check
cc -std=c11 -O2 -Wall -Wextra -Werror -Isrc/display tests/display_input.c src/display/input.c \
    -lXtst -lX11 -o "$work/input"
env -i HOME="$work" TMPDIR="$work" CREANCE_INPUT_TEST=isolated PATH="$PATH" \
    xvfb-run -a -n 881 -s '-screen 0 1024x768x24 -nolisten tcp' "$work/input"
cc -std=gnu11 -O2 -Wall -Wextra -Werror tests/display_scroll.c src/display/input.c \
    -o "$work/scroll" -lXdamage -lXfixes -lXext -lXtst -lX11 -lavcodec -lavutil
"$work/scroll"
cc -std=c11 -O2 -Wall -Wextra -Werror -shared -fPIC src/display/input.c \
    -lXtst -lX11 -o "$work/input.so"
env -i HOME="$work" TMPDIR="$work" CREANCE_INPUT_TEST=isolated PATH="$PATH" LC_ALL=C \
    xvfb-run -a -n 881 -s '-screen 0 1024x768x24 -nolisten tcp' \
    /bin/sh -ec '. ./src/display/utf8.sh; exec python3 -IB tests/display_xterm.py "$1"' sh "$work"
