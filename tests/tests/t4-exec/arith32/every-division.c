// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// Divisors of a byte, of a word with and without its highest bit, and larger,
// under dividends of all sizes: quotient * divisor + rest is the dividend, and
// the rest is smaller than the divisor.
#include "loomcc-test.h"
typedef short s16;
typedef long s32;
static u32 quotient(u32 a, u32 b) { return a / b; }
static u32 rest(u32 a, u32 b) { return a % b; }
static s32 signed_quotient(s32 a, s32 b) { return a / b; }
static s32 signed_rest(s32 a, s32 b) { return a % b; }
static u16 word_quotient(u16 a, u16 b) { return a / b; }
static u16 word_rest(u16 a, u16 b) { return a % b; }

static const u32 values[] = {
    1, 2, 3, 10, 0x7f, 0x80, 0xff, 0x100, 0x101, 0x1ff, 0x2710, 0x7fff, 0x8000, 0x8001, 0xfffe, 0xffff,
    0x10000, 0x10001, 0x12345, 0xff0000, 0x7fff8000, 0x7fffffff, 0x80000000, 0x8000ffff, 0xfffeffff, 0xffffffff
};
#define N (sizeof values / sizeof values[0])

int main(void) {
    u16 i, k;
    for (i = 0; i < N; i++) {
        for (k = 0; k < N; k++) {
            u32 a = values[i], b = values[k], q = quotient(a, b), r = rest(a, b);
            s32 sa = (s32)a, sb = (s32)b, sq, sr;
            u16 wa = (u16)a, wb = (u16)b;
            CHECK(r < b);
            CHECK(q * b + r == a);
            CHECK(q <= a);
            if (b != 0xffffffff) {
                sq = signed_quotient(sa, sb);
                sr = signed_rest(sa, sb);
                CHECK((u32)sq * b + (u32)sr == a);
                CHECK(sr == 0 || (sr < 0) == (sa < 0));
                CHECK((sr < 0 ? 0 - (u32)sr : (u32)sr) < (sb < 0 ? 0 - b : b));
            }
            if (wb) {
                q = word_quotient(wa, wb);
                r = word_rest(wa, wb);
                CHECK(r < wb && q * wb + r == wa);
            }
        }
    }
    return 0;
}
