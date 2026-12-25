// Long variables that are read where they are, as long as they hold the same.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

struct mover {
  i32 x, y, vx, vy;
};
static struct mover pl, many[4];
static i32 total, other;
static u32 bits;

__attribute__((noinline)) static void fall(void) {
  pl.vy += 0x2000;
  if (pl.vy > 0x40000) pl.vy = 0x40000;
  pl.x += pl.vx;
  pl.y += pl.vy;
}
__attribute__((noinline)) static void friction(void) {
  if (pl.vx > 0) {
    pl.vx -= 0x800;
    if (pl.vx < 0) pl.vx = 0;
  } else if (pl.vx < 0) {
    pl.vx += 0x800;
    if (pl.vx > 0) pl.vx = 0;
  }
}
__attribute__((noinline)) static i32 old_value(i32 *p) {
  i32 v = total;
  *p = v + 5;
  return v - total;
}
__attribute__((noinline)) static i32 old_kept(void) {
  i32 v = total;
  total = v + 70000;
  if (v > 100000) other = v;
  return v ^ total;
}
__attribute__((noinline)) static void bump(void) { total += 0x10000; }
__attribute__((noinline)) static i32 across_call(void) {
  i32 v = total, w;
  bump();
  w = total - v;
  other = w;
  bump();
  return w + other;
}
__attribute__((noinline)) static i32 all_movers(void) {
  u8 i;
  i32 s = 0;
  for (i = 0; i < 4; i++) {
    struct mover *m = &many[i];
    m->vy += 0x1800;
    if (m->vy > 0x20000) m->vy = 0x20000;
    m->x += m->vx;
    m->y += m->vy;
    s += m->y - m->x;
  }
  return s;
}
__attribute__((noinline)) static i32 joined(u8 way) {
  i32 v = total;
  if (way & 1) other = v + 1;
  if (way & 2) total = v - 1;
  return v + other;
}
__attribute__((noinline)) static i32 by_pointer(i32 *p, i32 *q) {
  *p += 3;
  *q += *p;
  if (*p > *q) return *p - *q;
  return *q - *p;
}
__attribute__((noinline)) static u32 mixed(void) {
  bits ^= 0x80000001u;
  if (bits & 0x10000) bits |= 6;
  bits = bits & 0xff00ffffu | bits << 1;
  return bits;
}

int main(void) {
  u8 i;
  pl.vy = 0x3f000, pl.vx = 0x900, pl.y = 0xffff;
  fall();
  CHECK(pl.vy == 0x40000 && pl.y == 0x4ffff && pl.x == 0x900);
  pl.vy = -0x1000;
  fall();
  CHECK(pl.vy == 0x1000 && pl.y == 0x50fff && pl.x == 0x1200);
  friction();
  CHECK(pl.vx == 0x100);
  friction();
  CHECK(pl.vx == 0);
  friction();
  CHECK(pl.vx == 0);
  pl.vx = -0x10900;
  friction();
  CHECK(pl.vx == -0x10100);
  pl.vx = -1;
  friction();
  CHECK(pl.vx == 0);
  total = 0x1fffe;
  CHECK(old_value(&total) == -5 && total == 0x20003);
  CHECK(old_value(&other) == 0 && other == 0x20008);
  CHECK(old_kept() == (0x20003 ^ (0x20003 + 70000)) && other == 0x20003);
  total = 7;
  CHECK(across_call() == 0x20000 && total == 0x20007);
  for (i = 0; i < 4; i++) many[i].vx = i * 0x4000L - 0x8000L, many[i].vy = i * 0x9000L, many[i].x = i, many[i].y = -70000L * i;
  // y: 0x1800, 0xa800 - 70000, 0x13800 - 140000, 0x1c800 - 210000; x: -0x8000, 1 - 0x4000, 2, 0x4003
  CHECK(all_movers() == 0x1800 + 0xa800L + 0x13800L + 0x1c800L - 420000L + 0x8000L + 0x4000L - 0x4000L - 6);
  CHECK(all_movers() != 0 && many[3].vy == 0x1e000);
  all_movers(), all_movers();
  CHECK(many[3].vy == 0x20000);
  total = 100000, other = 1;
  CHECK(joined(0) == 100001 && joined(1) == 200001 && joined(2) == 200001 && total == 99999 && joined(3) == 199999 && total == 99998);
  total = 10, other = 100000;
  CHECK(by_pointer(&total, &other) == 100000 && by_pointer(&total, &total) == 0 && total == 32);
  bits = 0x10002;
  CHECK(mixed() == ((0x80010007u & 0xff00ffffu) | 0x0002000eu));
  return 0;
}
