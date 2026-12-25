/* `7 - x`: x ^ 7 for an x up to 7, and a subtraction for any other. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static volatile u16 any = 0x1234;
static u8 seen[16];

int main(void)
{
    u8 k, mirror;
    u16 sum = 0, w;
    i16 s;

    for (k = 0; k < 8; ++k)
        seen[7 - k] = k + 1;
    for (k = 0; k < 8; ++k)
        CHECK(seen[k] == 8 - k);
    /* One more than fits. */
    for (k = 0; k <= 8; ++k) {
        mirror = 7 - k;
        sum += mirror;
        seen[mirror & 15] = k;
    }
    CHECK(sum == 28 + 255 && seen[15] == 8 && seen[0] == 7);
    for (sum = 0, k = 0; k < 4; ++k) {
        u8 col = any & 1 ? k : 3 - k;

        sum = sum * 8 + col;
    }
    CHECK(sum == ((3 * 8 + 2) * 8 + 1) * 8);
    w = any & 0xff;
    CHECK(255 - w == 0xcb && 256 - w == 0xcc && (u16)(0x7f - (w << 1)) == 0x17);
    s = (i16)(any & 15) - 8;
    CHECK(7 - s == 11 && (u16)(15 - s) == 19);
    w = any;
    CHECK((u16)(0xffff - w) == 0xedcb && -1 - (i16)w == (i16)0xedcb);
    k = any;
    CHECK((u8)(255 - k) == 0xcb && (u8)(15 - k) == 0xdb);
    return 0;
}
