/* Longs of which one word is wanted, known, or shared with a variable. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static volatile u32 v = 0x89abcdeful, w = 0x00012345ul, z = 0x0000fffful;
static volatile u16 h = 0xbeef;
static u32 seed = 0x12345678ul, stored;

static u32 next(void)
{
    seed ^= seed << 13;
    seed ^= seed >> 17;
    seed ^= seed << 5;
    return seed;
}

static u16 top_bits(u16 x)
{
    return (x >> 15) + ((x >> 14) << 4) + ((x >> 13) << 8);
}

static u32 swapped(u32 x)
{
    u16 low = (u16)x, high = (u16)(x >> 16);

    x += 0x10001ul;
    return ((u32)low << 16 | high) + (x & 0xfful);
}

static u32 turned(u32 x, u8 n)
{
    u16 low = (u16)x;

    while (n--) {
        x = x << 1 | x >> 31;
        low ^= (u16)(x >> 16);
    }
    return (x & 0xffff0000ul) | low;
}

int main(void)
{
    u32 a = v, b = w, c;
    u16 k = 0;

    CHECK((a & 0x80000000ul) != 0 && (a & 0x00080000ul) != 0 && (a & 0x00100000ul) == 0 && (a & 0x10ul) == 0);
    CHECK((b & 0xffff0000ul) == 0x10000ul && (b & 0xfffful) == 0x2345ul);
    CHECK((a & 0xfffful) > (b & 0xfffful) && (a & 0xffff0000ul) > (b & 0xffff0000ul));
    CHECK((i32)(a & 0xffff0000ul) < 0 && (i32)(b & 0xffff0000ul) > 0);
    c = (a & 0xfffful) * (b & 0xfffful);
    CHECK(c == 0x1c5f2e6bul);
    c = (z & 0xffffu) * (u32)h;
    CHECK(c == 0xbeee4111ul);
    c = (a >> 16) + b;
    CHECK(c == 0x0001acf0ul);
    c = b - (a >> 16);
    CHECK(c == 0x0000999aul);
    c = b + ((u32)h << 16);
    CHECK(c == 0xbef02345ul);
    c = ((u32)h << 16) - b;
    CHECK(c == 0xbeeddcbbul);
    c = ((u32)h << 16) | (b & 0x7ffful);
    CHECK(c == 0xbeef2345ul && (u16)(c >> 16) == h && (u16)(c >> 24) == 0xbe && (u16)((c ^ a) >> 16) == 0x3744);
    CHECK((u16)((a | b) & 0xf0f0u) == 0xe0e0 && (u16)(((a & 0x00ffff00ul) ^ 0x00120000ul) >> 16) == 0x00b9);
    CHECK(((i32)a >> 16) + (i32)b == (i32)0xacf0ul);
    CHECK(top_bits(h) == 0x521 && top_bits(0x7fff) == 0x310 && top_bits(0) == 0);
    CHECK(swapped(a) == 0xcdef8a9bul);
    CHECK(turned(a, 5) == 0x35791a8cul);
    while (k < 1000) {
        c = next();
        ++k;
    }
    CHECK(c == 0xe1d909c5ul && seed == c);
    stored = a;
    stored = b;
    CHECK(stored == b);
    return 0;
}
