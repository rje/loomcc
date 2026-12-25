// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// Values whose bounds the compiler follows: small ones, ones that are small
// only on one way, and ones that look small and are not.
#include "loomcc-test.h"

u16 table[8] = {1, 0x8000, 0xffff, 0x7fff, 255, 256, 12, 0};
volatile u16 zero;

u16 twice_plus(u16 i, u16 k) { return table[i & 7] * 2 + k; }

u16 clamp_add(u16 v, u16 k)
{
    if (v >= 12) return v + 5;
    return v + k;
}

u16 run(u16 from, u16 by)
{
    u16 v = from, n = 0;
    do {
        v = (v & 255) + by;
        n += v + n;
    } while (v < 300 && n < 40000u);
    return n + v;
}

u32 wide(u16 a, u16 b)
{
    u32 s = (u32)a + b;
    return s + (a & 255) + (b >> 8);
}

int main(void)
{
    u16 i, s = 0;
    for (i = 0; i < 8; i++) s = s * 3 + twice_plus(i + zero, i);
    CHECK(twice_plus(1, 1) == 1);
    CHECK(twice_plus(2, 1) == 0xffff);
    CHECK(twice_plus(3, 1) == 0xffff);
    CHECK(clamp_add(11, 0xffff) == 10);
    CHECK(clamp_add(12, 7) == 17);
    CHECK(clamp_add(0xfffe, 7) == 3);
    CHECK(run(250, 60) == 620);
    CHECK(run(10, 60) == 4040);
    CHECK(wide(0xffff, 0xffff) == 0x1ffffUL + 255 + 254);
    CHECK(s != 0);
    return 0;
}
