// loomcc-do: run
// loomcc-int: 16
// Two signed comparisons that make a range, at and around both ends. The
// second version of each reads its operands through volatile variables, which
// keeps the comparisons apart.
#include "loomcc-test.h"
typedef short s16;
typedef signed char s8;
typedef long s32;
#define CHECK_EQ(x, y) CHECK((x) == (y))
#define MIN (-32767 - 1)
volatile s16 vx, vlo, vhi;
volatile u16 vr;
#define RANGE(n, lo, hi)                                                     \
    static u16 open_##n(s16 x) { return x > (lo) && x < (hi); }              \
    static u16 closed_##n(s16 x) { if (x >= (lo) && x <= (hi)) return 1; return 0; } \
    static u16 outside_##n(s16 x) { if (x < (lo) || x > (hi)) return 1; return 0; } \
    static u16 turned_##n(s16 x) { if ((hi) >= x) if ((lo) < x) return 1; return 0; } \
    static void check_##n(s16 x) {                                           \
        u16 above, below, least, most;                                       \
        vx = x; vlo = (lo); vhi = (hi);                                      \
        vr = vx > vlo; above = vr; vr = vx < vhi; below = vr;                \
        vr = vx >= vlo; least = vr; vr = vx <= vhi; most = vr;               \
        CHECK_EQ(open_##n(x), above & below);                                \
        CHECK_EQ(closed_##n(x), least & most);                               \
        CHECK_EQ(outside_##n(x), 1 - (least & most));                        \
        CHECK_EQ(turned_##n(x), above & most);                               \
    }
RANGE(0, -32, 224)
RANGE(1, 0, 10)
RANGE(2, 1, 2)
RANGE(3, -5, -5)
RANGE(4, 5, 3)
RANGE(5, MIN, 0)
RANGE(6, -32767, 5)
RANGE(7, 0, 32767)
RANGE(8, 100, 32767)
RANGE(9, MIN, 32767)

// With a count that is not a constant.
static u16 below_byte(s16 x, u8 n) { if (x >= 0 && x < n) return 1; return 0; }
static u16 below_word(s16 x, s16 n) { if (x >= 0 && x < n) return 1; return 0; }
static u16 not_below(s16 x, u8 n) { if (x < 0 || x >= n) return 1; return 0; }

static const s16 values[] = { MIN, -32767, -33, -32, -31, -6, -5, -4, -1, 0, 1, 2, 3, 4, 5, 6, 9, 10, 11, 99, 100, 101, 223, 224, 225, 255, 256, 32766, 32767 };

int main(void) {
    u16 i, j;
    for (i = 0; i < sizeof values / sizeof values[0]; i++) {
        s16 x = values[i];
        check_0(x); check_1(x); check_2(x); check_3(x); check_4(x);
        check_5(x); check_6(x); check_7(x); check_8(x); check_9(x);
        for (j = 0; j < sizeof values / sizeof values[0]; j++) {
            s16 n = values[j];
            u16 least, most;
            vx = x; vlo = 0; vhi = n;
            vr = vx >= vlo; least = vr; vr = vx < vhi; most = vr;
            CHECK_EQ(below_word(x, n), least & most);
            vhi = (u8)n;
            vr = vx < vhi; most = vr;
            CHECK_EQ(below_byte(x, (u8)n), least & most);
            CHECK_EQ(not_below(x, (u8)n), 1 - (least & most));
        }
    }
    return 0;
}
