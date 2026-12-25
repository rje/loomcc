// loomcc-do: run
// loomcc-int: 16
// Loads that look the same with something between them that may have changed
// the memory. Functions called twice, and pointers, keep the compiler from knowing more.
#include "loomcc-test.h"
#define NOINLINE
struct unit { short x, y; u8 hp, kind; u16 score; };
union both { u16 w; u8 b[2]; };
struct unit units[4];
u16 table[8];
u8 bytes[8];
union both mix;
u16 plain;
static const u16 fixed[4] = { 10, 20, 30, 40 };

NOINLINE void other(void) { plain += 5; units[1].x = 77; }
NOINLINE u16 through(u16 *p) { u16 a = plain; *p = 9; return a * 16 + plain; }
NOINLINE u16 twice(struct unit *a, struct unit *b) { u16 s = a->hp; b->hp++; s = s * 10 + a->hp; b->hp++; return s * 10 + a->hp; }
NOINLINE u16 fields(struct unit *u) { u16 s = u->x; u->y = 5; s += u->x; u->x = 6; s += u->x * 100; return s + u->y; }
NOINLINE u16 indexed(u16 i, u16 j) { u16 a = table[i]; table[j] = 50; return a * 100 + table[i]; }
NOINLINE u16 near_by(u16 i) { u16 a = table[i]; table[i + 1] = 7; table[i] = 8; return a * 100 + table[i] * 10 + table[i + 1]; }
NOINLINE u16 parts(void) { u16 a; mix.w = 0x1234; a = mix.b[0]; mix.b[1] = 0x56; return a + mix.w; }
NOINLINE u16 across(void) { u16 a = plain, b = units[1].x; other(); return a * 1000 + plain * 10 + (units[1].x == b); }
NOINLINE u16 local_kept(u16 n) { u16 v[3]; v[0] = n; v[1] = n + 1; other(); return v[0] + v[1]; }
NOINLINE void change(u16 *p) { *p += 100; }
NOINLINE u16 local_changed(u16 n) { u16 v = n, a; change(&v); a = v; change(&v); return a + v; }
NOINLINE u16 copied(void) { struct unit u = units[2]; u16 a = u.score; units[2].score = 3; u = units[2]; return a * 10 + u.score; }
NOINLINE u16 constant(u16 i) { u16 a = fixed[i]; other(); table[i] = 1; return a + fixed[i]; }
NOINLINE u16 byte_store(u16 i) { u8 *p = (u8 *)&table[0]; u16 a; table[0] = 0x0101; a = table[0]; p[i] = 0xff; return a ^ table[0]; }
NOINLINE u16 one_way(u16 c, u16 *p) { u16 a = plain; if (c) *p = 60; return a * 100 + plain; }
NOINLINE u16 both_ways(u16 c) { if (c) table[3] = 4; else table[3] = 5; return table[3] * 10 + table[3]; }
NOINLINE u16 in_loop(u16 n) { u16 s = 0, i; for (i = 0; i < n; i++) { s += table[5]; if (i == 2) table[5] = 100; s += table[5]; } return s; }
NOINLINE u16 swapped(u16 n) { u16 a = 1, b = 2, t; while (n--) { t = a; a = b; b = t; } return a * 10 + b; }
NOINLINE u16 copies(u16 n) { u16 a = n, b = a, c; a++; c = b; b = a; a++; return a * 100 + b * 10 + c; }
NOINLINE u8 stored_byte(u16 v) { bytes[1] = (u8)v; return bytes[1] + (bytes[1] > 200); }
NOINLINE short stored_sign(u16 v) { signed char *p = (signed char *)&bytes[2]; *p = (signed char)v; return *p; }
NOINLINE u16 wrap(u16 i) { u8 *p = bytes; p[(u16)(i + 65535u)] = 3; bytes[0] = 1; return p[(u16)(i + 65535u)]; }

int main(void)
{
    plain = 2;
    CHECK(through(&plain) == 2 * 16 + 9);
    CHECK(through(&table[0]) == 9 * 16 + 9);
    units[0].hp = 1; units[1].hp = 5;
    CHECK(twice(&units[0], &units[0]) == 123);
    CHECK(twice(&units[1], &units[2]) == 555);
    units[3].x = 4;
    CHECK(fields(&units[3]) == 4 + 4 + 600 + 5);
    table[1] = 1; table[2] = 2;
    CHECK(indexed(1, 1) == 150);
    CHECK(indexed(2, 3) == 202);
    CHECK(near_by(4) == 87);
    CHECK(parts() == (u16)(0x34 + 0x5634));
    plain = 1; units[1].x = 0;
    CHECK(across() == 1060);
    CHECK(local_kept(10) == 21);
    CHECK(local_changed(1) == 302);
    units[2].score = 8;
    CHECK(copied() == 83);
    CHECK(constant(2) == 60);
    CHECK(byte_store(0) == 0xfe && byte_store(1) == 0xfe00);
    plain = 6;
    CHECK(one_way(0, &plain) == 606);
    CHECK(one_way(1, &plain) == 660);
    CHECK(both_ways(0) == 55 && both_ways(1) == 44);
    table[5] = 1;
    CHECK(in_loop(5) == 5 + 100 + 400);
    CHECK(swapped(3) == 21 && swapped(4) == 12);
    CHECK(copies(1) == 321);
    CHECK(stored_byte(0x1ff) == 0);
    CHECK(stored_byte(0x107) == 7);
    CHECK(stored_sign(0x1fe) == -2);
    CHECK(wrap(1) == 1);
    return 0;
}
