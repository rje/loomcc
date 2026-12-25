// The test of a loop asks what is stepped by the size of an element, and not
// the counter, if neither can be too large.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

struct item { u8 x, y, tile, how; };
static struct item items[64];
static i16 words[300];
static u8 rows[40][6];

__attribute__((noinline)) static void hide(u8 from) {
  u8 k;
  for (k = from; k < 64; k++) items[k].y = 240;
}
__attribute__((noinline)) static i16 sum(u8 from, u8 to) {
  i16 s = 0;
  u8 k;
  for (k = from; k < to; k++) s += words[k];
  return s;
}
__attribute__((noinline)) static u16 first(u16 n) {
  // Too many for a multiple: 2 * n may not fit.
  u16 k, s = 0;
  for (k = 0; k < n; k++) {
    if (k >= 300) break;
    s += words[k];
  }
  return s + k;
}
__attribute__((noinline)) static u16 by_threes(u8 from) {
  u16 s = 0;
  i16 k;
  for (k = from; k < 40; k += 3) s = 3 * s + rows[k][2];
  return s;
}
__attribute__((noinline)) static u8 read_after(u8 from) {
  u8 k;
  for (k = from; k < 64; k++)
    if (items[k].y != 240) break;
  return k;
}
__attribute__((noinline)) static u16 backwards(u8 from) {
  u16 s = 0;
  u8 k;
  for (k = from; k > 2; k--) s = 2 * s + items[k].tile;
  return s;
}
__attribute__((noinline)) static void fill(u8 n, u8 with) {
  u8 k;
  for (k = 0; k < n; k++) {
    items[k].x = with;
    items[k].how = with;
  }
}

int main(void) {
  u16 k;
  for (k = 0; k < 300; k++) words[k] = 7 * k - 900;
  for (k = 0; k < 64; k++) items[k].tile = k;
  for (k = 0; k < 40; k++) rows[k][2] = k;
  hide(60);
  CHECK(items[59].y == 0 && items[60].y == 240 && items[63].y == 240);
  hide(64);
  hide(200);
  CHECK(items[59].y == 0 && items[0].y == 0);
  CHECK(read_after(60) == 64 && read_after(59) == 59 && read_after(70) == 70);
  hide(0);
  CHECK(items[0].y == 240 && items[0].x == 0 && items[0].tile == 0 && items[63].tile == 63);
  CHECK(sum(0, 3) == -2679 && sum(5, 5) == 0 && sum(9, 5) == 0 && sum(254, 255) == 878);
  CHECK(first(0) == 0 && first(2) == (u16)(-1793 + 2) && first(65535u) == (u16)(44850ul * 7 - 270000ul + 300));
  CHECK(by_threes(34) == 34 * 3 + 37 && by_threes(40) == 0 && by_threes(255) == 0);
  CHECK(backwards(5) == 5 * 4 + 4 * 2 + 3 && backwards(2) == 0);
  fill(0, 9);
  CHECK(items[0].x == 0);
  fill(33, 9);
  CHECK(items[32].x == 9 && items[32].how == 9 && items[33].x == 0 && items[33].how == 0);
  return 0;
}
