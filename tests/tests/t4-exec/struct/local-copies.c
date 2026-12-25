// loomcc-do: run
// loomcc-int: 16
// Small structures in local variables: copied whole and in part, overlapped
// by unions, set by members and all at once, of odd size, with pointers and
// arrays in them, and in loops.
#include "loomcc-test.h"
struct vec { u16 x, y; };
struct line { struct vec from, to; };
struct odd { u8 a, b, c; };
struct mix { u8 kind; u16 *at; u8 list[3]; long big; };
union view { u16 w[2]; u8 b[4]; struct vec v; };
volatile u16 in;
u16 store[6];
struct vec places[3] = { { 1, 2 }, { 30, 40 }, { 500, 600 } };
struct odd odds[2] = { { 1, 2, 3 }, { 4, 5, 6 } };
struct line far_line;

static struct vec vec(u16 x, u16 y) { struct vec v; v.x = x; v.y = y; return v; }
static struct vec plus(struct vec a, struct vec b) { a.x += b.x; a.y += b.y; return a; }
static struct vec turned(struct vec a) { return vec(a.y, a.x); }
u16 chain(u16 x) { struct vec a = vec(x, 2), b = plus(a, turned(a)); b = plus(b, places[1]); return b.x * 3 + b.y; }
u16 nested(u16 x) {
    struct line l, m;
    l.from = places[0]; l.to = vec(x, x + 1); m = l; l.from.x = 9;
    m.to.y += l.from.x; far_line = m;
    return m.from.x + m.to.x * 10 + m.to.y * 100;
}
u16 part_set(u16 x) { struct line l, m; l.to.y = x; m = l; if (x & 1) m.to = l.to; return m.to.y; }
u16 bytes_of(u16 x) { union view v; v.w[0] = x; v.w[1] = 0x1234; return v.b[1] * 256 + v.b[2]; }
u16 through_union(u16 x) { union view v, u; v.v = vec(x, 7); u = v; return u.w[0] + u.w[1]; }
u16 cleared(u16 x) { struct mix m = { 0 }; u16 r; m.list[1] = (u8)x; if (x > 5) m.at = &store[2]; r = m.list[0] + m.list[1] + m.list[2] + m.kind + (u16)m.big; if (m.at) r += *m.at; return r; }
u16 odd_size(u16 i) { struct odd a = odds[i], b; b = a; b.b += 10; odds[0] = b; return b.a * 100 + b.b + a.b + odds[0].c; }
u16 in_loop(u16 n) { struct vec v = vec(0, 1), w; u16 i; for (i = 0; i < n; i++) { w = v; v.x = w.y; v.y = w.x + w.y; } return v.x; }
u16 swapped(u16 x) { struct vec a = vec(x, 1), b = vec(2, x + 5), t; t = a; a = b; b = t; return a.x * 1000 + a.y * 100 + b.x * 10 + b.y; }
u16 indexed(u16 i) { u16 v[4]; v[0] = 5; v[1] = 6; v[2] = 7; v[3] = 8; return v[i] + v[1]; }
u16 fixed_index(u16 x) { u16 v[3]; v[0] = x; v[1] = v[0] * 2; v[2] = v[1] + v[0]; return v[2]; }
static void add_to(struct vec *v, u16 n) { v->x += n; }
u16 given_away(u16 x) { struct vec v = vec(x, 3), w; add_to(&v, 4); w = v; add_to(&w, 1); return v.x * 10 + w.x + w.y; }
u16 word_as_bytes(u16 x) { struct vec v; u8 *p = (u8 *)&v; v.x = x; v.y = 1; p[1] = 7; return v.x + v.y; }
long wide(long x) { struct mix m, n; m.big = x; m.kind = 3; n = m; return n.big * n.kind; }
struct vec picked(u16 i) { struct vec v; if (i) v = places[i]; else v = vec(8, 9); return v; }

int main(void) {
    struct vec p;
    CHECK(chain(5) == (5 + 2 + 30) * 3 + 2 + 5 + 40);
    CHECK(nested(3) == 1 + 30 + (4 + 9) * 100);
    CHECK(far_line.from.y == 2 && far_line.to.x == 3 && far_line.to.y == 13);
    CHECK(part_set(6) == 6 && part_set(7) == 7);
    CHECK(bytes_of(0xabcd) == 0xab34);
    CHECK(through_union(30) == 37);
    store[2] = 1000;
    CHECK(cleared(4) == 4 && cleared(6) == 1006);
    CHECK(odd_size(1) == 400 + 15 + 5 + 6);
    CHECK(odds[0].a == 4 && odds[0].b == 15 && odds[0].c == 6 && odds[1].a == 4 && odds[1].b == 5);
    CHECK(in_loop(10) == 55);
    CHECK(swapped(3) == 2000 + 800 + 30 + 1);
    CHECK(indexed(3) == 14 && indexed(0) == 11);
    CHECK(fixed_index(7) == 21);
    CHECK(given_away(1) == 50 + 6 + 3);
    CHECK(word_as_bytes(0x0201) == 0x0702);
    CHECK(wide(100000) == 300000);
    in = 2; p = picked(in); CHECK(p.x == 500 && p.y == 600);
    in = 0; p = picked(in); CHECK(p.x == 8 && p.y == 9);
    return 0;
}
