// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// Shifts of 32-bit values by every constant: the whole result, its low word
// and byte, in the place of the operand, and from memory. Compared with
// shifting one place at a time.
#include "loomcc-test.h"
typedef signed char s8;
typedef short s16;
typedef long s32;
typedef unsigned long w32;
struct body { u16 pad; s32 x; w32 y; } bodies[3];
volatile u16 one = 1;
w32 slow_left, slow_right;
s32 slow_signed;

#define SHIFT(n)                                                               \
    static void by_##n(w32 u, s32 s, struct body *b)                           \
    {                                                                          \
        w32 l = u << n, r = u >> n, v = u;                                     \
        s32 a = s >> n, t = s;                                                 \
        CHECK(l == slow_left); CHECK(r == slow_right); CHECK(a == slow_signed); \
        CHECK((u16)(u >> n) == (u16)slow_right);                               \
        CHECK((s16)(s >> n) == (s16)slow_signed);                              \
        CHECK((u8)(u >> n) == (u8)slow_right);                                 \
        CHECK((s8)(s >> n) == (s8)slow_signed);                                \
        CHECK((u16)(u << n) == (u16)slow_left);                                \
        CHECK((u16)(b->x >> n) == (u16)slow_signed);                           \
        CHECK((u16)(b->y >> n) == (u16)slow_right);                            \
        CHECK((u16)((b->x >> n) - 4) == (u16)((u16)slow_signed - 4));          \
        CHECK((b->x >> n) + b->y == slow_signed + u);                          \
        v <<= n; CHECK(v == slow_left);                                        \
        v = u; v >>= n; CHECK(v == slow_right);                                \
        t >>= n; CHECK(t == slow_signed);                                      \
        b->x >>= n; CHECK(b->x == slow_signed);                                \
        b->y <<= n; CHECK(b->y == slow_left);                                  \
    }
SHIFT(0) SHIFT(1) SHIFT(2) SHIFT(3) SHIFT(4) SHIFT(5) SHIFT(6) SHIFT(7)
SHIFT(8) SHIFT(9) SHIFT(10) SHIFT(11) SHIFT(12) SHIFT(13) SHIFT(14) SHIFT(15)
SHIFT(16) SHIFT(17) SHIFT(18) SHIFT(19) SHIFT(20) SHIFT(21) SHIFT(22) SHIFT(23)
SHIFT(24) SHIFT(25) SHIFT(26) SHIFT(27) SHIFT(28) SHIFT(29) SHIFT(30) SHIFT(31)

static void (*const all[32])(w32, s32, struct body *) = {
    by_0, by_1, by_2, by_3, by_4, by_5, by_6, by_7, by_8, by_9, by_10, by_11, by_12, by_13, by_14, by_15,
    by_16, by_17, by_18, by_19, by_20, by_21, by_22, by_23, by_24, by_25, by_26, by_27, by_28, by_29, by_30, by_31 };

// 16-bit signed shifts, alone and with a sum after them.
#define WORD(n) CHECK((s16)(x >> n) == slow[n]); CHECK((s16)((x >> n) + 9) == (s16)(slow[n] + 9)); CHECK((s16)(9 - (x >> n)) == (s16)(9 - slow[n]));
static void words(s16 x)
{
    s16 slow[16], v = x;
    u16 i;
    for (i = 0; i < 16; i++) { slow[i] = v; v >>= one; }
    WORD(0) WORD(1) WORD(2) WORD(3) WORD(4) WORD(5) WORD(6) WORD(7)
    WORD(8) WORD(9) WORD(10) WORD(11) WORD(12) WORD(13) WORD(14) WORD(15)
}

static const w32 values[] = { 0, 1, 0x80, 0xff, 0x100, 0x7fff, 0x8000, 0xffff, 0x10000, 0x12345678, 0x7fffffff, 0x80000000, 0x89abcdef, 0xffff0000, 0xffffffff, 0x01800180 };

int main(void)
{
    u16 i, n;
    for (i = 0; i < sizeof values / sizeof values[0]; i++) {
        slow_left = slow_right = values[i];
        slow_signed = (s32)values[i];
        for (n = 0; n < 32; n++) {
            bodies[1].x = (s32)values[i]; bodies[1].y = values[i];
            all[n](values[i], (s32)values[i], &bodies[1]);
            CHECK(bodies[1].pad == 0 && bodies[2].pad == 0);
            slow_left <<= one; slow_right >>= one; slow_signed >>= one;
        }
        words((s16)values[i]);
        words((s16)(values[i] >> 16));
    }
    return 0;
}
