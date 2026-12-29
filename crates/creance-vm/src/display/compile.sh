/usr/bin/cat >display.c <<'DISPLAY_C'
@DISPLAY_C@
DISPLAY_C
/usr/bin/cat >input.c <<'INPUT_C'
@INPUT_C@
INPUT_C
/usr/bin/cat >input.h <<'INPUT_H'
@INPUT_H@
INPUT_H
/usr/bin/gcc -std=gnu11 -Wall -Wextra -Werror -O2 display.c input.c -o helper \
    -lXdamage -lXfixes -lXext -lXtst -lX11 -lavcodec -lavutil
