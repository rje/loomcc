/* Shifts by nearly 16 bits, and rotations: the bits that stay go round
   through the carry. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

#define BY(n) \
    __attribute__((noinline)) static u16 left##n(u16 x) { return x << n; } \
    __attribute__((noinline)) static u16 right##n(u16 x) { return x >> n; } \
    __attribute__((noinline)) static u16 round##n(u16 x) { return x << n | x >> (16 - n); }
BY(1) BY(2) BY(4) BY(7) BY(8) BY(9) BY(11) BY(12) BY(13) BY(14) BY(15)

static u16 doubled(u16 x, int n)
{
    while (n--)
        x += x;
    return x;
}

static u16 halved(u16 x, int n)
{
    while (n--)
        x /= 2;
    return x;
}

int main(void)
{
    static const u16 values[] = {0, 1, 2, 3, 0x8000, 0x7fff, 0xffff, 0x5555, 0xaaaa, 0x1234, 0xfedc, 0x0ff0, 0x4001};
    u16 k;

    for (k = 0; k < sizeof values / sizeof *values; ++k) {
        u16 x = values[k];

#define SAME(n)                                                                \
    CHECK(left##n(x) == doubled(x, n));                                        \
    CHECK(right##n(x) == halved(x, n));                                        \
    CHECK(round##n(x) == (u16)(doubled(x, n) + halved(x, 16 - n)));
        SAME(1) SAME(2) SAME(4) SAME(7) SAME(8) SAME(9) SAME(11) SAME(12) SAME(13) SAME(14) SAME(15)
    }
    return 0;
}
