// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// Constant bytes side by side are stored as one word, and a counter whose old
// value was read before is stepped in memory: not where something between reads
// or writes there.
#include "loomcc-test.h"
typedef struct { u8 x, y, tile, attr; } object;
object all[8];
u8 bytes[16], now, other;
u16 big, seen;
volatile u8 port[4];

void order(u8 i) { bytes[i + 1] = 0x34; bytes[i] = 0x12; bytes[i + 2] = 0x56; bytes[i + 3] = 0x78; }
u8 read_between(u8 i, u8 j) { u8 r; bytes[i] = 1; r = bytes[j]; bytes[i + 1] = 2; return r; }
void write_between(u8 i, u8 j) { bytes[i] = 1; bytes[j] = 9; bytes[i + 1] = 2; }
void same_twice(u8 i) { bytes[i] = 1; bytes[i] = 3; bytes[i + 1] = 2; }
u8 index_changes(u8 i) { bytes[i] = 7; i++; bytes[i] = 8; i += 2; bytes[i] = 9; return i; }
void pointer(u8 *p) { p[3] = 0; p[2] = 0xff; *p = 5; p[1] = 6; }
void ports(void) { port[0] = 1; port[1] = 2; port[1] = 3; }
static void set(object *o, u8 x) { o->x = x; o->y = 0; o->tile = 0x42; o->attr = 0x32; }
void copy_between(u8 i, u8 j) { all[i].x = 1; all[j] = all[i]; all[i].y = 2; }

void put(u8 x) {
  u8 n = now;
  if (n >= 6) return;
  set(&all[n], x);
  now = n + 1;
}
u8 step_aliased(u8 *p) { u8 n = now; *p = 50; now = n + 1; return n; }
u8 step_kept(void) { u8 n = now; now = n + 1; return n; }
void step_down(void) { u8 n = now; other = n; now = n - 1; }
void step_other(void) { u8 n = now; now = 7; other = n; now = n + 1; }
void step_word(void) { u16 n = big; seen = n; big = n + 1; }
void step_narrow(void) { u16 n = big; seen = n & 0xff; *(u8 *)&big = (u8)(n + 1); }
static void bump(void) { now += 10; }
void (*volatile call)(void) = bump;
void step_over_call(void) { u8 n = now; call(); now = n + 1; }
void step_in_loop(u8 count) { while (count--) { u8 n = now; bytes[n & 15] = n; if (n & 1) now = n + 1; else now = n - 1; } }

int main(void) {
  u8 i, k;
  order(2);
  CHECK(bytes[1] == 0 && bytes[2] == 0x12 && bytes[3] == 0x34 && bytes[4] == 0x56 && bytes[5] == 0x78 && bytes[6] == 0);
  bytes[8] = 77;
  CHECK(read_between(8, 8) == 1 && read_between(8, 9) == 2 && read_between(9, 8) == 1);
  CHECK(bytes[8] == 1 && bytes[9] == 1 && bytes[10] == 2);
  write_between(3, 3); CHECK(bytes[3] == 9 && bytes[4] == 2);
  write_between(5, 6); CHECK(bytes[5] == 1 && bytes[6] == 2);
  same_twice(0); CHECK(bytes[0] == 3 && bytes[1] == 2);
  CHECK(index_changes(11) == 14 && bytes[11] == 7 && bytes[12] == 8 && bytes[14] == 9);
  pointer(bytes + 4); CHECK(bytes[4] == 5 && bytes[5] == 6 && bytes[6] == 0xff && bytes[7] == 0);
  ports(); CHECK(port[0] == 1 && port[1] == 3);
  all[2].y = 99; copy_between(2, 3);
  CHECK(all[3].x == 1 && all[3].y == 99 && all[2].y == 2);
  copy_between(2, 2); CHECK(all[2].x == 1 && all[2].y == 2);

  for (i = 0; i < 9; i++) put(i + 100);
  CHECK(now == 6);
  for (i = 0; i < 6; i++) CHECK(all[i].x == i + 100 && all[i].y == 0 && all[i].tile == 0x42 && all[i].attr == 0x32);
  CHECK(all[6].tile == 0);

  CHECK(step_aliased(&now) == 6 && now == 7);
  CHECK(step_aliased(&other) == 7 && now == 8 && other == 50);
  CHECK(step_kept() == 8 && now == 9);
  step_down(); CHECK(now == 8 && other == 9);
  step_other(); CHECK(now == 9 && other == 8);
  now = 255; CHECK(step_kept() == 255 && now == 0);
  step_down(); CHECK(now == 255 && other == 0);
  big = 0x12ff; step_word(); CHECK(big == 0x1300 && seen == 0x12ff);
  big = 0x12ff; step_narrow(); CHECK(big == 0x1200 && seen == 0xff);
  now = 5; step_over_call(); CHECK(now == 6);
  step_in_loop(1); CHECK(now == 5 && bytes[6] == 6);
  step_in_loop(4); CHECK(now == 5);
  k = now; CHECK(k == 5);
  return 0;
}
