// loomcc-do: run
// loomcc-int: 16
// Shifts by five to eight places, of which all bits count, or only some, or
// whose operand is small, against single steps.
#include "loomcc-test.h"
typedef short s16;
volatile u16 step;

static u16 up(u16 x, u8 n) { step = x; while (n--) step = step << 1; return step; }
static u16 down(u16 x, u8 n) { step = x; while (n--) step = step >> 1; return step; }

static u16 w5(u16 x) { return x << 5; }
static u16 w6(u16 x) { return x << 6; }
static u16 w7(u16 x) { return x << 7; }
static u16 w8(u16 x) { return x << 8; }
static u16 b5(u8 x) { return x << 5; }
static u16 b6(u8 x) { return x << 6; }
static u16 b7(u8 x) { return x << 7; }
static u16 b8(u8 x) { return x << 8; }
static u16 d5(u16 x) { return x >> 5; }
static u16 d6(u16 x) { return x >> 6; }
static u16 d7(u16 x) { return x >> 7; }
static u16 d8(u16 x) { return x >> 8; }
static u16 small6(u16 x) { return (x & 0x3fff) >> 6; }
static u16 small7(u16 x) { return (x & 0x7fff) >> 7; }
static u16 part6(u16 x) { return (x >> 6) & 0x3c; }
static u16 part7(u16 x) { return (x >> 7) & 1; }
static u16 part_up7(u16 x) { return (x << 7) & 0x7f00; }
static u8 byte7(u16 x) { return x >> 7; }
static u16 there_and_back(u8 x) { return (u16)(x >> 1) << 7; }
static u16 twice(u16 x) { return ((x >> 7) & 0x1f) << 5; }
static u16 thrice(u16 x) { u16 a = (x & 0x7f) << 7; u16 b = (a >> 6) & 0xff; return (b << 6) + (a >> 8); }
static s16 s6(s16 x) { return x >> 6; }
static s16 s7(s16 x) { return x >> 7; }
static u16 cell(u8 pal, char c) { return 0x2000 | (u16)pal << 10 | (u8)(c - 32); }

int main(void) {
    static const u16 values[] = { 0, 1, 2, 3, 0x1f, 0x40, 0x7f, 0x80, 0xa5, 0xff, 0x100, 0x155, 0x1ff, 0x3fff, 0x4000, 0x5aa5, 0x7fff, 0x8000, 0x8181, 0xc3c3, 0xffff };
    u16 i;
    for (i = 0; i < sizeof values / sizeof values[0]; i++) {
        u16 x = values[i], y = x & 0xff, r;
        CHECK(w5(x) == up(x, 5)); CHECK(w6(x) == up(x, 6)); CHECK(w7(x) == up(x, 7)); CHECK(w8(x) == up(x, 8));
        CHECK(b5((u8)x) == up(y, 5)); CHECK(b6((u8)x) == up(y, 6)); CHECK(b7((u8)x) == up(y, 7)); CHECK(b8((u8)x) == up(y, 8));
        CHECK(d5(x) == down(x, 5)); CHECK(d6(x) == down(x, 6)); CHECK(d7(x) == down(x, 7)); CHECK(d8(x) == down(x, 8));
        CHECK(small6(x) == down(x & 0x3fff, 6)); CHECK(small7(x) == down(x & 0x7fff, 7));
        CHECK(part6(x) == (down(x, 6) & 0x3c)); CHECK(part7(x) == (down(x, 7) & 1));
        CHECK(part_up7(x) == (up(x, 7) & 0x7f00)); CHECK(byte7(x) == (down(x, 7) & 0xff));
        CHECK(there_and_back((u8)x) == up(down(y, 1), 7));
        CHECK(twice(x) == up(down(x, 7) & 0x1f, 5));
        r = up(x & 0x7f, 7); CHECK(thrice(x) == (u16)(up(down(r, 6) & 0xff, 6) + down(r, 8)));
        r = down(x, 6); if (x & 0x8000) r |= 0xfc00; CHECK((u16)s6((s16)x) == r);
        r = down(x, 7); if (x & 0x8000) r |= 0xfe00; CHECK((u16)s7((s16)x) == r);
        step = 0x2000; step |= up(y & 7, 10); step |= (y - 32) & 0xff; r = step; CHECK(cell(y & 7, (char)y) == r);
    }
    return 0;
}
