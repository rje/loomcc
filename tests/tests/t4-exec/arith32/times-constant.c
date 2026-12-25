/* Longs times constants, by shifts and additions or not. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static volatile u32 inputs[] = {0, 1, 7, 0xffff, 0x10000ul, 0x12345678ul, 0xfffffffful, 0x80000001ul, 99999ul};

static u32 slow(u32 x, u32 y)
{
    u32 sum = 0;

    for (; y; y >>= 1, x <<= 1)
        if (y & 1)
            sum += x;
    return sum;
}

#define TIMES(n) CHECK(x * (n) == slow(x, (n))); CHECK((i32)x * (i32)(n) == (i32)slow(x, (n)))

int main(void)
{
    u8 i;

    for (i = 0; i < sizeof inputs / sizeof *inputs; ++i) {
        u32 x = inputs[i];

        TIMES(3ul);
        TIMES(5ul);
        TIMES(7ul);
        TIMES(10ul);
        TIMES(12ul);
        TIMES(15ul);
        TIMES(60ul);
        TIMES(100ul);
        TIMES(255ul);
        TIMES(256ul);
        TIMES(320ul);
        TIMES(1000ul);
        TIMES(0x10001ul);
        TIMES(65535ul);
        TIMES(0xfffffffful);
        TIMES(0xfffffffdul);
        TIMES(0xc0000000ul);
        TIMES(0x80000000ul);
        TIMES(1103515245ul);
        x *= 6;
        CHECK(x == slow(inputs[i], 6));
    }
    return 0;
}
