// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// Products of two words, signed, unsigned and mixed, of words and bytes, by
// constants, and of longs, against the sum of shifted factors.
#include "loomcc-test.h"
typedef short s16;
typedef signed char s8;
typedef long s32;

static s32 both_signed(s16 a, s16 b) { return (s32)a * b; }
static u32 both_unsigned(u16 a, u16 b) { return (u32)a * b; }
static s32 mixed(s16 a, u16 b) { return (s32)a * (s32)(u32)b; }
static s32 by_byte(s16 a, u8 b) { return (s32)a * b; }
static s32 by_signed_byte(u8 a, s8 b) { return (s32)a * b; }
static u32 bytes(u8 a, u8 b) { return (u32)a * b; }
static s32 square(s16 a) { return (s32)a * a; }
static s16 fixed(s16 a, s16 b) { return ((s32)a * b) >> 8; }
static u16 high(u16 a, u16 b) { return ((u32)a * b) >> 16; }
static s32 by_large(s16 a) { return (s32)a * 0x7531; }
static s32 by_minus(s16 a) { return (s32)a * -300; }
static u32 by_unsigned(u16 a) { return (u32)a * 0xfedcu; }
static s32 both_kinds(s16 a) { return (s32)a * 0xfedcL; }
static s32 longs(s32 a, s32 b) { return a * b; }
static s32 sum(const s16 *v, u8 n) {
    s32 t = 0;
    u8 i;
    for (i = 0; i < n; i++) t += (s32)v[i] * v[n - 1 - i];
    return t;
}

volatile u32 left, right;
static u32 product(u32 a, u32 b) {
    u32 t = 0;
    left = a;
    right = b;
    while (right) {
        if (right & 1) t += left;
        left <<= 1;
        right >>= 1;
    }
    return t;
}

static const u16 values[] = { 0, 1, 2, 0x7f, 0x80, 0xff, 0x100, 0x101, 0x1ff, 0x1234, 0x7fff, 0x8000, 0x8001, 0xff00, 0xff01, 0xffff };
#define N (sizeof values / sizeof values[0])
static s16 list[5] = { -300, 7, 32767, -32768, 12345 };

int main(void) {
    u16 i, k;
    s32 t = 0;
    for (i = 0; i < N; i++) {
        u16 a = values[i];
        s16 sa = (s16)a;
        CHECK((u32)square(sa) == product((s32)sa, (s32)sa));
        CHECK((u32)by_large(sa) == product((s32)sa, 0x7531));
        CHECK((u32)by_minus(sa) == product((s32)sa, (u32)(s32)-300));
        CHECK(by_unsigned(a) == product(a, 0xfedcu));
        CHECK((u32)both_kinds(sa) == product((s32)sa, 0xfedcu));
        for (k = 0; k < N; k++) {
            u16 b = values[k];
            s16 sb = (s16)b;
            u32 want = product((s32)sa, (s32)sb);
            CHECK((u32)both_signed(sa, sb) == want);
            CHECK((u16)fixed(sa, sb) == (u16)(want >> 8));
            want = product(a, b);
            CHECK(both_unsigned(a, b) == want);
            CHECK(high(a, b) == (u16)(want >> 16));
            CHECK((u32)mixed(sa, b) == product((s32)sa, b));
            CHECK((u32)by_byte(sa, (u8)b) == product((s32)sa, (u8)b));
            CHECK((u32)by_signed_byte((u8)a, (s8)b) == product((u8)a, (s32)(s8)b));
            CHECK(bytes((u8)a, (u8)b) == product((u8)a, (u8)b));
            want = (u32)a << 16 | b;
            CHECK((u32)longs((s32)want, sb) == product(want, (s32)sb));
            CHECK((u32)longs((s32)want, (s32)((u32)b << 16 | a)) == product(want, (u32)b << 16 | a));
        }
    }
    for (i = 0; i < 5; i++) t += product((s32)list[i], (s32)list[4 - i]);
    CHECK(sum(list, 5) == t);
    return 0;
}
