// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// Shifts, masks, divisions and comparisons whose operands have bits known to
// be zero, or whose results are only partly used. Each is checked against the
// same steps through volatile variables.
#include "loomcc-test.h"
typedef short s16;
typedef signed char s8;
typedef long s32;
#define CHECK_EQ(x, y) CHECK((x) == (y))
volatile u16 a, b;
volatile s16 s;
volatile u8 c;
volatile s8 d;

static u16 down_up(u16 x) { return (x >> 4) << 4; }
static u16 down_up_signed(s16 x) { return (x >> 3) << 3; }
static u16 up_down(u16 x) { return (u16)(x << 5) >> 5; }
static s16 up_down_signed(s16 x) { return (s16)(x << 5) >> 5; }
static u16 up_up(u16 x) { return (x << 7) << 9; }
static u16 down_down(u16 x) { return (x >> 3) >> 4; }
static s16 down_down_signed(s16 x) { return (x >> 9) >> 9; }
static u8 low_of_shift(s16 x) { return x >> 4; }
static u8 low_of_long_shift(s16 x) { return x >> 9; }
static u16 byte_quarter(u8 x) { return x / 4; }
static u16 byte_rest(u8 x) { return x % 16; }
static s16 word_quarter(s16 x) { return x / 4; }
static s16 word_rest(s16 x) { return x % 16; }
static u16 byte_tenth(u8 x) { return x / 10 * 100 + x % 10; }
static u16 small_over(u8 x) { return x / 300 + x % 300; }
static u16 set_then_mask(u16 x) { return (x | 0xf0) & 0xf; }
static u16 flip_then_mask(u16 x) { return (x ^ 0xff00) & 0xff; }
static u16 flip_mask_shared(u16 x) { return (x ^ 0x0ff0) & 0xff; }
static u16 adds(u16 x) { return x + 5 - 9 + 0x7fff - 2; }
static u16 high_nibble(u16 x) { return (u8)((x >> 8) & 1) | (u8)(x & 0xfe); }
static u16 wide_byte(s8 x) { return (u8)x; }
static u16 sign_byte(s8 x) { return (u16)(s16)x; }
static u16 mult_mask(u8 x) { return (x * 8) & 7; }
static u16 fits(u8 x) { return (x < 256) + (x >= 0) * 2 + (x == 300) * 4 + (x > 255) * 8 + (x * 4 <= 1020) * 16; }
static u16 last(u8 x) { return (x <= 254) + (x > 254) * 2 + (x >= 255) * 4; }
static u16 u_last(u16 x) { return (x <= 65534u) + (x > 65534u) * 2 + (x > 65535u) * 4 + (x <= 65535u) * 8; }
static u16 s_last(s16 x) { return (x <= 32766) + (x > 32766) * 2 + (x > -1) * 4 + (x <= -1) * 8 + (x > -2) * 16; }
static s32 long_down(s32 x) { return (x >> 20) >> 15; }
static u32 long_up(u32 x) { return (x >> 12) << 12; }
static u16 long_low(u32 x) { return (u16)(x + 0x12340000); }
static u16 long_fits(u16 x) { return (u32)x < 65536 && (u32)x * 2 <= 131070; }
static u16 counted(u16 n) { u16 i, t = 0; for (i = 0; i < 5; i++) t = (t * 2 + n) & 0x1ff; return t; }

static const u16 values[] = { 0, 1, 2, 3, 7, 8, 15, 16, 31, 127, 128, 129, 254, 255, 256, 300, 511, 4095, 0x7ffe, 0x7fff, 0x8000, 0x8001, 0xfff0, 0xfffe, 0xffff };

int main(void) {
    u16 i;
    for (i = 0; i < sizeof values / sizeof values[0]; i++) {
        u16 x = values[i], r, k;
        s16 q;
        u32 big = (u32)x << 16 | (u16)~x;
        a = x; a = a >> 4; a = a << 4; CHECK_EQ(down_up(x), a);
        s = (s16)x; s = s >> 3; a = (u16)s; a = a << 3; CHECK_EQ(down_up_signed((s16)x), a);
        a = x; a = a << 5; r = a; s = (s16)r; a = a >> 5; CHECK_EQ(up_down(x), a);
        s = s >> 5; q = s; CHECK_EQ(up_down_signed((s16)x), q);
        CHECK_EQ(up_up(x), 0);
        a = x; a = a >> 3; a = a >> 4; CHECK_EQ(down_down(x), a);
        CHECK_EQ(down_down_signed((s16)x), x >= 0x8000 ? -1 : 0);
        s = (s16)x; s = s >> 4; c = (u8)s; CHECK_EQ(low_of_shift((s16)x), c);
        s = (s16)x; s = s >> 9; c = (u8)s; CHECK_EQ(low_of_long_shift((s16)x), c);
        c = (u8)x; a = c; b = 4; a = a / b; CHECK_EQ(byte_quarter((u8)x), a);
        a = c; b = 16; a = a % b; CHECK_EQ(byte_rest((u8)x), a);
        s = (s16)x; q = s; k = 0; if (q < 0) { q = -q; k = 1; } a = (u16)q; a = a / 4; r = a; if (k) r = 0 - r; CHECK_EQ((u16)word_quarter((s16)x), r);
        a = (u16)q; a = a % 16; r = a; if (k) r = 0 - r; CHECK_EQ((u16)word_rest((s16)x), r);
        a = c; b = 10; r = a / b; r = r * 100; r += a % b; CHECK_EQ(byte_tenth((u8)x), r);
        CHECK_EQ(small_over((u8)x), c);
        a = x; b = 0xf0; r = a | b; a = r; b = 0xf; r = a & b; CHECK_EQ(set_then_mask(x), r);
        a = x; b = 0xff; r = a & b; CHECK_EQ(flip_then_mask(x), r);
        a = x; b = 0x0ff0; r = a ^ b; a = r; b = 0xff; r = a & b; CHECK_EQ(flip_mask_shared(x), r);
        a = x; b = 0x7ff9; r = a + b; CHECK_EQ(adds(x), r);
        a = x; b = 1; r = a >> 8; r = r & b; b = 0xfe; r = r | (a & b); CHECK_EQ(high_nibble(x), r);
        CHECK_EQ(wide_byte((s8)x), c);
        d = (s8)x; s = d; CHECK_EQ(sign_byte((s8)x), (u16)s);
        CHECK_EQ(mult_mask((u8)x), 0);
        CHECK_EQ(fits((u8)x), 1 + 2 + 16);
        CHECK_EQ(last((u8)x), c == 255 ? 6 : 1);
        CHECK_EQ(u_last(x), x == 0xffff ? 10 : 9);
        r = x == 0x7fff ? 2 : 1;
        r += x < 0x8000 ? 4 : 8;
        if (x < 0x8000 || x == 0xffff) r += 16;
        CHECK_EQ(s_last((s16)x), r);
        CHECK_EQ(long_down((s32)big), x >= 0x8000 ? -1 : 0);
        CHECK(long_up(big) == (big & 0xfffff000));
        CHECK_EQ(long_low(big), (u16)~x);
        CHECK_EQ(long_fits(x), 1);
        r = 0; for (k = 0; k < 5; k++) { a = r; a = a * 2; a = a + x; b = 0x1ff; r = a & b; } CHECK_EQ(counted(x), r);
    }
    return 0;
}
