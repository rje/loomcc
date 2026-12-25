// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// The cases in which an optimisation must not be made, or only in part:
// each function is one step away from the shape that a pass looks for. (Found
// with testbed/faults, which leaves a pass's conditions out one by one.)
#include "loomcc-test.h"
typedef signed char s8;
typedef short s16;
typedef long s32;
typedef unsigned long w32;
#define KEEP static __attribute__((noinline))

u8 table[16]; u16 words[16]; w32 longs[4]; u8 grid[4][4];
u16 calls;
volatile u8 port;
KEEP void touch(void) { calls++; }

// Structures: members that overlap, are read in halves, are copied in part.
struct in { u8 a; u16 b; u8 c; };
struct out { u8 x; struct in i; u8 y; };
union both { u16 w; u8 b[2]; };
struct mixed { u8 k; union both u; u8 z; };
KEEP u16 part(u8 p, u16 q)
{
    struct out o; struct in n;
    o.x = 1; o.i.a = p; o.i.b = q; o.i.c = 3; o.y = 4;
    n = o.i;
    n.b++;
    o.i = n;
    return (u16)(o.i.b + o.x * 100 + o.i.a + o.i.c + o.y);
}
KEEP u16 halves(u16 w)
{
    struct mixed m, n;
    m.k = 7; m.u.w = w; m.z = 9;
    n = m;
    n.u.b[1] ^= 0xff;
    m = n;
    return (u16)(m.u.w + m.k + m.z);
}
KEEP u16 watched(u8 v)
{
    volatile struct { u8 a; u8 b; } s;
    s.a = v; s.b = v; s.a++;
    return (u16)(s.a * 256 + s.b);
}
struct quad { u8 a, b, c, d; };
KEEP u16 only_copied(const struct quad *p)
{
    struct quad s = *p, t;
    t = s; s.b = 0;
    return (u16)((t.a + t.b * 2) + (t.c * 4 + t.d * 8) + s.b);
}
struct odd { u8 a; u8 pad[3]; u8 e; };
KEEP void carried(struct odd *to, const struct odd *from) { struct odd s = *from; s.a++; *to = s; }

// Values that change between where they are made and used.
KEEP u16 widened_then_changed(u8 a, u8 b)
{
    u16 x = a, y = b, r;
    a += 1; b -= 1;
    r = x < y;
    if (a > 3) r |= (u16)((x == y) << 1);
    r |= (u16)((s16)(s8)a < (s16)(s8)b) << 2;
    return (u16)(r | (a == b) << 3);
}
KEEP u16 signs(s8 a, s8 b)
{
    u16 x = (u16)a, y = (u16)b;
    return (u16)((x < y) | (x <= y) << 1 | (a < b) << 2 | (a <= b) << 3 | (x == y) << 4 | ((u8)a < (u8)b) << 5);
}
KEEP u16 copied(u16 a, u16 n)
{
    u16 b = a, c = 0;
    while (n--) { c += b; a++; if (n & 1) b = a; }
    return (u16)(a + b * 16 + c * 256);
}
KEEP u16 swap(u16 a, u16 b, u8 n) { u16 t; while (n--) { t = a; a = b; b = t; } return (u16)(a * 256 + b); }

// Loads kept from being reused.
KEEP u16 through_pointer(u16 *p, u16 i) { u16 a = words[i]; *p = 77; return (u16)(a * 2 + words[i]); }
KEEP u16 through_byte(u8 *p) { u16 a = words[2]; p[1] = 1; return (u16)(a + words[2]); }
KEEP u16 through_call(void) { u16 a = calls; touch(); return (u16)(a * 16 + calls); }
KEEP u16 own_index(u8 i) { i = table[i]; i = table[i]; return (u16)(i * 16 + table[i]); }
KEEP u16 moved_index(u16 i) { u16 a = words[i]; i++; return (u16)(a + words[i] * 2); }
KEEP u8 twice(void) { u8 a = port; port = 9; return (u8)(a + port); }

// Addresses: one with an index of its own, a long, one used in a loop.
KEEP u16 addresses(u16 i, u16 j)
{
    u8 *p = &table[i]; w32 *q = &longs[i & 3]; u8 *r = grid[i & 3]; u16 k, s = 0;
    s += p[0]; s += p[1];
    *q += 0x10001; s += (u16)(*q >> 16);
    s += r[j]; s += r[j ^ 1];
    for (k = 0; k < 3; k++) { s += p[2]; p[2]++; }
    return s;
}

// A byte that is also wanted widened.
KEEP u16 both_ways(u8 a, u8 b)
{
    u8 c = (u8)(a + b); u16 w = c;
    table[c & 7] = c;
    words[w & 7] = w;
    if ((s8)c < 5) w += 1000;
    if (c > 5) w += 2000;
    return (u16)(w + (u8)(1 << (c & 7)) + (u8)(c << 1));
}
KEEP u16 to_itself(u8 i) { u8 *p = table; u16 w = i; p[i] = i; return (u16)(w + p[w]); }
KEEP u8 by_itself(u8 c) { u16 w = c; u8 s = (u8)(c << (c & 3)); return (u8)(s + w); }

// Ranges that are no range.
KEEP u8 never(s16 x) { return x > 5 && x < 3; }
KEEP u8 outside(s16 x) { return x < -5 || x > 9; }
KEEP u8 at_ends(s16 x) { return (x >= -32767 - 1 && x <= 4) + 2 * (x >= 4 && x <= 32767); }
KEEP u8 below(s16 x, s16 n) { return x >= 0 && x < n; }
KEEP u8 below_len(s16 x, u8 n) { return x >= 0 && x < n; }

// Shifts one after another, up to the whole width.
KEEP u16 shifts(u16 x, u8 b)
{
    u16 r = (u16)((x << 9) << 7) + (u16)((x >> 8) >> 8) + (u16)((x << 4) >> 12) + (u16)((x >> 12) << 14);
    r += (u16)((u16)b >> 9) + (u16)((u16)b << 8 >> 4);
    return (u16)(r + (((s16)x >> 9) >> 9) + (u8)((u8)(b << 5) << 4));
}
KEEP u16 factors(u16 x, s16 y) { return (u16)(x / 32768 + x % 32768 + y / 2 + y % 2 + x * 0x8000 + (y & 0x7fff) % 16); }
KEEP w32 long_words(w32 x, w32 y) { u16 a = (u16)(x + y), b = (u16)((x ^ y) >> 8), c = (u16)(x << 3), d = (u16)-x; return ((w32)a << 16 | b) ^ ((w32)c << 16 | d); }

// Byte counters, signed ones read as unsigned and the reverse.
KEEP u16 counters(u8 n)
{
    u16 s = 0; s8 i; u8 j;
    for (i = (s8)n; i >= 0; i -= 3) s += (u16)(u8)i;
    for (i = 120; i > 100; i++) s += (u16)i;
    for (j = 250; j > 5; j += 2) s += (u16)(s16)(s8)j;
    for (i = -3; (u8)i > 2; i++) s += (u16)i;
    for (j = n; j != 0; j -= 7) if (j < 7) break; else s ^= j;
    return s;
}
// A loop that waits, and one that only looks so.
KEEP u16 until(u16 n) { u16 i = 0; while (words[i] != n) i++; return i; }

int main(void)
{
    u16 i;
    struct odd o1 = { 1, { 2, 3, 4 }, 5 }, o2; struct quad qd = { 1, 2, 3, 4 };
    CHECK(part(5, 0x1ff) == 0x200 + 112); CHECK(halves(0x1234) == (u16)(0xed34 + 16)); CHECK(watched(255) == 255);
    CHECK(only_copied(&qd) == 1 + 4 + 12 + 32);
    carried(&o2, &o1); CHECK(o2.a == 2 && o2.pad[0] == 2 && o2.pad[1] == 3 && o2.pad[2] == 4 && o2.e == 5 && o1.a == 1);
    CHECK(widened_then_changed(5, 5) == 2); CHECK(widened_then_changed(4, 6) == (1 | 8)); CHECK(widened_then_changed(255, 0) == 0);
    CHECK(widened_then_changed(127, 1) == 4);
    CHECK(signs(-1, 1) == (4 | 8)); CHECK(signs(1, -1) == (1 | 2 | 32)); CHECK(signs(-3, -3) == (2 | 8 | 16)); CHECK(signs(-9, -3) == (1 | 2 | 4 | 8 | 32));
    CHECK(copied(1, 4) == (u16)(5 + 4 * 16 + (1 + 2 + 2 + 4) * 256));
    CHECK(swap(1, 2, 3) == 0x201); CHECK(swap(1, 2, 4) == 0x102);
    for (i = 0; i < 16; i++) { words[i] = i; table[i] = (u8)(i ^ 5); grid[i >> 2][i & 3] = (u8)i; }
    CHECK(through_pointer(&words[3], 3) == 83); CHECK(through_pointer(&words[4], 5) == 15);
    words[2] = 5; CHECK(through_byte((u8 *)&words[2]) == 5 + 261);
    CHECK(through_call() == 1); CHECK(own_index(3) == (3 * 16 + 6)); words[4] = 4; CHECK(moved_index(4) == 14);
    port = 1; CHECK(twice() == 10);
    longs[1] = 0xffff; CHECK(addresses(1, 2) == (4 + 7) + 2 + (6 + 7) + (6 + 7 + 8)); CHECK(table[3] == 9 && longs[1] == 0x20000);
    CHECK(both_ways(250, 10) == 4 + 1000 + 16 + 8); CHECK(table[4] == 4 && words[4] == 4);
    CHECK(both_ways(100, 100) == 200 + 1000 + 2000 + 1 + 144); CHECK(both_ways(3, 3) == 6 + 2000 + 64 + 12);
    CHECK(to_itself(9) == 18); CHECK(by_itself(0x43) == (u8)(0x18 + 0x43));
    CHECK(!never(4) && !never(6) && !never(2)); CHECK(outside(-6) && outside(10) && !outside(-5) && !outside(9) && !outside(0));
    CHECK(at_ends(4) == 3 && at_ends(-32767 - 1) == 1 && at_ends(5) == 2 && at_ends(32767) == 2);
    CHECK(!below(-1, 5) && below(0, 5) && !below(5, 5) && !below(0, -5) && !below(-7, -5)); CHECK(!below(3, -5));
    CHECK(!below_len(-1, 200) && below_len(199, 200) && !below_len(200, 200));
    CHECK(shifts(0xabcd, 0x9b) == (u16)(0 + 0 + 0xb + 0x8000 + 0 + 0x9b0 - 1 + 0));
    CHECK(factors(0x9001, -3) == (u16)(1 + 0x1001 - 1 - 1 + 0x8000 + 13)); CHECK(factors(0x7ffe, 5) == (u16)(0 + 0x7ffe + 2 + 1 + 0 + 5));
    CHECK(long_words(0x12345678, 0x0fedcba9) == (((w32)0x2221 << 16 | 0xd99d) ^ ((w32)0xb3c0 << 16 | 0xa988)));
    CHECK(counters(10) == (u16)((((10 + 7 + 4 + 1) + (120 + 121 + 122 + 123 + 124 + 125 + 126 + 127) - (6 + 4 + 2) - (3 + 2 + 1)) ^ 10)));
    words[7] = 0x4321; CHECK(until(0x4321) == 7);
    return 0;
}
