// Shifts down, a mask and shifts up, in every order of size, as for a tile of
// a map from a position; and fields of a few bits.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static u8 map[16][32];
static u16 words[32][8];
static const u8 flat[256] = {[3 * 16 + 5] = 7, [255] = 9, [0] = 1};
struct bits {
  unsigned on : 1;
  unsigned way : 2;
  unsigned frame : 5;
  unsigned palette : 3;
  int lean : 4;
  unsigned last : 1;
};
static struct bits b, some[3];

__attribute__((noinline)) static u8 tile(i16 x, i16 y) { return map[(y >> 3) & 15][(x >> 3) & 31]; }
__attribute__((noinline)) static u16 word(i16 x, i16 y) { return words[y >> 3][x >> 5 & 7]; }
__attribute__((noinline)) static u8 one(i16 x, i16 y) { return flat[(y >> 4) * 16 + (x >> 4)]; }
__attribute__((noinline)) static u16 place(i16 x, i16 y) { return 0x400 + ((y >> 3 & 31) << 5) + (x >> 3 & 31); }
__attribute__((noinline)) static u16 a(u16 x) { return (x >> 3 & 31) << 1; }
__attribute__((noinline)) static u16 c(u16 x) { return (x >> 3 & 31) << 3; }
__attribute__((noinline)) static u16 d(i16 x) { return (x >> 4) * 2; }
__attribute__((noinline)) static u16 e(i16 x) { return (x >> 5 & 0x7ff) << 7; }
__attribute__((noinline)) static u16 g(i16 x) { return (x >> 12 & 0xfe) << 6; }
__attribute__((noinline)) static u16 h(i16 x) { return (x >> 3) * 2; }
__attribute__((noinline)) static u16 twice(u16 x) {
  u16 n = x >> 4 & 15;
  return (n << 6) + n;
}
__attribute__((noinline)) static u16 up_down(u16 x) { return (u16)(x << 3) >> 5; }
__attribute__((noinline)) static u16 down_less(u16 x) { return (u16)(x << 7) >> 2; }
__attribute__((noinline)) static u16 plus(u16 x) { return ((x >> 4 & 7) + 3) << 4; }
__attribute__((noinline)) static u16 plus_all(i16 x) { return ((x >> 4) + 3) << 4; }
__attribute__((noinline)) static void change(struct bits *p, u8 f) {
  p->frame = f;
  p->on = 1;
  p->way++;
  p->palette += 3;
  p->lean--;
}
__attribute__((noinline)) static u16 sum(struct bits *p) { return p->on + p->way * 3 + p->frame * 7 + p->palette + p->last; }

int main(void) {
  u8 k;
  map[3][5] = 77;
  map[15][31] = 78;
  words[31][7] = 0x1234;
  words[2][1] = 0x5678;
  CHECK(tile(5 * 8 + 7, 3 * 8) == 77 && tile(-1, -1) == 78 && tile(-8 * 27, 19 * 8 + 7) == 77 && tile(0, 0) == 0);
  CHECK(word(255, 255) == 0x1234 && word(-1, 248) == 0x1234 && word(32, 16) == 0x5678);
  CHECK(one(5 * 16 + 15, 3 * 16 + 1) == 7 && one(255, 255) == 9 && one(-16, 16) == 0 && one(-1, 256) == 9);
  CHECK(place(-1, -1) == 0x7ff && place(8, 16) == 0x441 && place(0, 0) == 0x400);
  CHECK(a(0xffff) == 62 && a(0x15) == 4 && c(0xffff) == 0xf8 && c(0x123) == 0x20);
  CHECK(d(-1) == 0xfffe && d(-17) == 0xfffc && d(0x7fff) == 0xffe && d(16) == 2);
  CHECK(e(-1) == 0xff80 && e(0x1234) == (u16)(0x91 << 7) && g(-1) == 0x3f80 && g(0x7000) == 6 << 6);
  CHECK(h(-1) == 0xfffe && h(-9) == 0xfffc && h(0x7fff) == 0x1ffe && h(9) == 2);
  CHECK(twice(0x57) == (5 << 6) + 5 && up_down(0xffff) == 0x7ff && up_down(0x1234) == 0x48d);
  CHECK(down_less(0xffff) == 0x3fe0 && down_less(0x123) == (0x9180 >> 2));
  CHECK(plus(0xffff) == 160 && plus(0x25) == 80 && plus_all(-1) == 0x20 && plus_all(0x7ff5) == 0x8020u);
  b.last = 1;
  b.lean = -8;
  for (k = 0; k < 7; k++) change(&b, 40 + k);
  CHECK(b.on == 1 && b.way == 3 && b.frame == 14 && b.palette == 5 && b.lean == 1 && b.last == 1);
  CHECK(sum(&b) == 1 + 9 + 98 + 5 + 1);
  change(&some[1], 31);
  CHECK(some[1].frame == 31 && some[1].way == 1 && some[1].lean == -1 && sum(&some[0]) == 0 && sum(&some[2]) == 0);
  return 0;
}
