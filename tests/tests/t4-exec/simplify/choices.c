// loomcc-do: run
// loomcc-int: 16
// Choices between constants, signs as numbers, bits found by a variable
// number, masks with a hole, offsets in indexes and shifts by even counts,
// against the same with branches and single steps through volatile variables.
#include "loomcc-test.h"
typedef short s16;
typedef signed char s8;
#define CHECK_EQ(x, y) CHECK((u16)(x) == (u16)(y))
volatile u16 step;
u8 bytes[600];
u16 words[40];

static u16 sign(s16 x) { return x < 0 ? 1 : 0; }
static u16 no_sign(s16 x) { return x < 0 ? 0 : 1; }
static u8 sign_of_byte(s8 x) { return x < 0; }
static u16 not_negative_byte(s8 x) { return x >= 0 ? 4 : 0; }
static u16 any(u8 x) { return x ? 2 : 0; }
static u16 none(u8 x) { return x ? 0 : 8; }
static u16 one_of(u16 x) { return x == 7 || x == 256; }
static u16 below(u8 x, u8 y) { return x < y ? 1 : 0; }
static u16 at_least(u16 x) { u16 r = 0; if (x >= 300) r = 2; return r; }
static u16 not_at_least(u16 x) { u16 r = 1; if (x >= 300) r = 0; return r; }
static u16 reads_itself(u16 x) { if (x > 9) x = 1; else x = 0; return x; }
static u16 changes(u16 x) { u16 r = x; if (r == 5) r = 0; return r; }
static u16 other_numbers(s16 x) { return x < 0 ? 3 : 0; }
static long wide(u16 x) { return x > 9 ? 1L : 0L; }
static u16 twice(s16 x, u8 y) { return (x < 0 ? 1 : 0) | (y ? 2 : 0); }
static u16 nested(s16 x, u8 y) { if (x < 0 ? 1 : 0) return y ? 10 : 20; return y ? 30 : 40; }
static u8 bit(u16 x, u8 n) { return x >> (n & 15) & 1; }
static u16 bit_of_byte(u8 x, u8 n) { return x >> (n & 7) & 1; }
static u16 bit_of_signed(s16 x, u8 n) { return x >> (n & 15) & 1; }
static u16 if_bit(u16 x, u8 n) { if (x >> (n & 15) & 1) return 11; return 12; }
static u16 unless_bit(const u8 *map, u16 i) { if (!(map[i >> 3] >> (i & 7) & 1)) return 1; return 2; }
static u16 clear(u16 x, u8 n) { return x & ~(1 << (n & 15)); }
static u16 clear_two(u16 x, u8 n) { return x & ~(3 << ((n & 3) << 1)); }
static u16 both(u16 x, u8 n) { u16 m = 1 << (n & 15); return (x & ~m) + m; }
static u16 up_even(u16 x, u8 n) { return x << ((n & 7) * 2); }
static u16 down_even(u16 x, u8 n) { return x >> (n & 14); }
static s16 signed_even(s16 x, u8 n) { return x >> ((n & 3) << 1); }
static u8 further(u8 i) { return bytes[512 + (i >> 2)]; }
static u16 further_word(u8 i) { return words[(i & 15) + 20]; }
static u8 wraps(u16 i) { return bytes[(u16)(i + 5)]; }
static void set_further(u8 i, u8 v) { bytes[(i & 63) + 500] = v; bytes[(i & 63) + 501] ^= v; }
static u16 table_after_load(u8 i, u8 n) { return bytes[i + 300] & ~(3 << ((n & 3) << 1)); }

int main(void) {
    static const u16 values[] = { 0, 1, 2, 5, 7, 9, 10, 0x55, 0x7f, 0x80, 0x81, 0xff, 0x100, 299, 300, 0x7fff, 0x8000, 0xa5a5, 0xff00, 0xffff };
    u16 i, n;
    for (i = 0; i < 600; i++) bytes[i] = (u8)(i * 7 + (i >> 8));
    for (i = 0; i < 40; i++) words[i] = i * 1111;
    for (i = 0; i < sizeof values / sizeof values[0]; i++) {
        u16 x = values[i], r;
        u8 b = (u8)x;
        step = x;
        r = (step & 0x8000) != 0;
        CHECK_EQ(sign((s16)x), r); CHECK_EQ(no_sign((s16)x), !r);
        CHECK_EQ(other_numbers((s16)x), r ? 3 : 0);
        CHECK_EQ(twice((s16)x, b), r + (b ? 2 : 0));
        CHECK_EQ(nested((s16)x, b), (r ? 10 : 30) + (b ? 0 : 10));
        CHECK_EQ(sign_of_byte((s8)b), b >> 7); CHECK_EQ(not_negative_byte((s8)b), b < 128 ? 4 : 0);
        CHECK_EQ(any(b), (b != 0) * 2); CHECK_EQ(none(b), (b == 0) * 8);
        CHECK_EQ(one_of(x), i == 4 || i == 12);
        CHECK_EQ(below(b, 0x80), b < 0x80); CHECK_EQ(below(0x80, b), b > 0x80);
        CHECK_EQ(at_least(x), i >= 14 ? 2 : 0); CHECK_EQ(not_at_least(x), i < 14);
        CHECK_EQ(reads_itself(x), i >= 6); CHECK_EQ(changes(x), i == 3 ? 0 : x);
        CHECK(wide(x) == (i >= 6));
        for (n = 0; n < 16; n++) {
            u16 k, m, down, up, even;
            step = 1; for (k = 0; k < n; k++) step = step << 1; m = step;
            r = (x & m) != 0;
            CHECK_EQ(bit(x, (u8)n), r); CHECK_EQ(bit_of_signed((s16)x, (u8)n), r); CHECK_EQ(if_bit(x, (u8)n), 12 - r);
            CHECK_EQ(clear(x, (u8)n), x - (r ? m : 0)); CHECK_EQ(both(x, (u8)n), x | m);
            if (n < 8) CHECK_EQ(bit_of_byte(b, (u8)n), (b & m) != 0);
            CHECK_EQ(unless_bit((const u8 *)values, i * 16 + n), 1 + r);
            even = (n & 3) * 2;
            step = 3; for (k = 0; k < even; k++) step = step << 1; m = step;
            CHECK_EQ(clear_two(x, (u8)n), x & (m ^ 0xffff));
            CHECK_EQ(table_after_load(b, (u8)n), bytes[b + 300] & (m ^ 0xffff));
            step = x; for (k = 0; k < (n & 7) * 2; k++) step = step << 1; up = step;
            CHECK_EQ(up_even(x, (u8)n), up);
            step = x; for (k = 0; k < (n & 14); k++) step = step >> 1; down = step;
            CHECK_EQ(down_even(x, (u8)n), down);
            step = x; for (k = 0; k < even; k++) step = step >> 1 | (step & 0x8000); down = step;
            CHECK_EQ(signed_even((s16)x, (u8)n), down);
        }
        r = 512 + (b >> 2); CHECK_EQ(further(b), bytes[r]);
        r = 20 + (b & 15); CHECK_EQ(further_word(b), r * 1111);
        step = x + 5; r = step; if (r < 600) CHECK_EQ(wraps(x), bytes[r]);
        r = 500 + (b & 63); n = bytes[r + 1]; set_further(b, 0x3c);
        CHECK(bytes[r] == 0x3c && bytes[r + 1] == (n ^ 0x3c));
    }
    return 0;
}
