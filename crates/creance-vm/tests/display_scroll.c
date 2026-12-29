/* Pure image tests. Never open an X display or create an SSH connection. */
#define main guest_program
#include "../src/display/display.c"
#undef main
#include <assert.h>

enum { W = 512, H = 384 };
static uint32_t a[H][W], b[H][W];

int main(void) {
    for (int i = 0; i < H; ++i)
        for (int j = 0; j < W; ++j)
            a[i][j] = i * W + j;
    int top, bottom;
    for (int dy = -32; dy <= 32; dy++) {
        if (!dy) continue;
        memset(b, 0, sizeof(b));
        for (int j = 40; j < H-32; ++j)
            memcpy(b[j], a[j+dy], sizeof(a[0]));
        int actual = find_scroll((uint8_t *)a, (uint8_t *)b, W, H, &top, &bottom);
        assert(actual == dy && top == 40 && bottom == 32);
        /* A single damaged pixel outside the sampled rows precludes copying. */
        b[H/3][W-2] ^= 1;
        assert(!find_scroll((uint8_t *)a, (uint8_t *)b, W, H, &top, &bottom));
    }
    assert(!find_scroll((uint8_t *)a, (uint8_t *)a, W, H, &top, &bottom));
    puts("PASS lossless scroll, both directions, corrupt interior and unchanged rows");
}
