// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// 32-bit numbers: compared with constants, where one word may decide; made
// from words; read, changed and stored where they are; read in part.
#include "loomcc-test.h"
typedef unsigned char u8;
typedef unsigned short u16;
typedef short s16;
typedef signed char s8;
typedef long s32;
typedef unsigned long u32;
typedef struct { s32 x, y, dx, dy; } body;
typedef struct { s32 x, y; } point;
typedef union { s32 l; u16 w[2]; u8 b[4]; } parts;

const s32 values[20] = {0L, 1L, -1L, 2L, 65535L, 65536L, 65537L, -65536L, -65535L, -65537L, 32767L, 32768L, -32768L, 2147483647L, (-2147483647L - 1), 305419896L, -305419896L, 1073676288L, 1073741824L, -1073741824L};
body all[5];
point points[6];
s32 total, other;
u32 bits;
u16 sum;
u8 at;
static void mix(u16 v) { sum = (u16)((sum << 1 | sum >> 15) ^ v); }
static void mixl(s32 v) { mix((u16)v); mix((u16)((u32)v >> 16)); }

void signs(s32 v) {
  if (v < 0L) mix(1); else mix(2);
  if (v <= 0L) mix(1); else mix(2);
  if (v > 0L) mix(1); else mix(2);
  if (v >= 0L) mix(1); else mix(2);
  if (v == 0L) mix(1); else mix(2);
  if (v != 0L) mix(1); else mix(2);
  if (v < 1L) mix(1); else mix(2);
  if (v <= 1L) mix(1); else mix(2);
  if (v > 1L) mix(1); else mix(2);
  if (v >= 1L) mix(1); else mix(2);
  if (v == 1L) mix(1); else mix(2);
  if (v != 1L) mix(1); else mix(2);
  if (v < -1L) mix(1); else mix(2);
  if (v <= -1L) mix(1); else mix(2);
  if (v > -1L) mix(1); else mix(2);
  if (v >= -1L) mix(1); else mix(2);
  if (v == -1L) mix(1); else mix(2);
  if (v != -1L) mix(1); else mix(2);
  if (v < 2L) mix(1); else mix(2);
  if (v <= 2L) mix(1); else mix(2);
  if (v > 2L) mix(1); else mix(2);
  if (v >= 2L) mix(1); else mix(2);
  if (v == 2L) mix(1); else mix(2);
  if (v != 2L) mix(1); else mix(2);
  if (v < 65535L) mix(1); else mix(2);
  if (v <= 65535L) mix(1); else mix(2);
  if (v > 65535L) mix(1); else mix(2);
  if (v >= 65535L) mix(1); else mix(2);
  if (v == 65535L) mix(1); else mix(2);
  if (v != 65535L) mix(1); else mix(2);
  if (v < 65536L) mix(1); else mix(2);
  if (v <= 65536L) mix(1); else mix(2);
  if (v > 65536L) mix(1); else mix(2);
  if (v >= 65536L) mix(1); else mix(2);
  if (v == 65536L) mix(1); else mix(2);
  if (v != 65536L) mix(1); else mix(2);
  if (v < 65537L) mix(1); else mix(2);
  if (v <= 65537L) mix(1); else mix(2);
  if (v > 65537L) mix(1); else mix(2);
  if (v >= 65537L) mix(1); else mix(2);
  if (v == 65537L) mix(1); else mix(2);
  if (v != 65537L) mix(1); else mix(2);
  if (v < -65536L) mix(1); else mix(2);
  if (v <= -65536L) mix(1); else mix(2);
  if (v > -65536L) mix(1); else mix(2);
  if (v >= -65536L) mix(1); else mix(2);
  if (v == -65536L) mix(1); else mix(2);
  if (v != -65536L) mix(1); else mix(2);
  if (v < -65535L) mix(1); else mix(2);
  if (v <= -65535L) mix(1); else mix(2);
  if (v > -65535L) mix(1); else mix(2);
  if (v >= -65535L) mix(1); else mix(2);
  if (v == -65535L) mix(1); else mix(2);
  if (v != -65535L) mix(1); else mix(2);
  if (v < 2147483647L) mix(1); else mix(2);
  if (v <= 2147483647L) mix(1); else mix(2);
  if (v > 2147483647L) mix(1); else mix(2);
  if (v >= 2147483647L) mix(1); else mix(2);
  if (v == 2147483647L) mix(1); else mix(2);
  if (v != 2147483647L) mix(1); else mix(2);
  if (v < (-2147483647L - 1)) mix(1); else mix(2);
  if (v <= (-2147483647L - 1)) mix(1); else mix(2);
  if (v > (-2147483647L - 1)) mix(1); else mix(2);
  if (v >= (-2147483647L - 1)) mix(1); else mix(2);
  if (v == (-2147483647L - 1)) mix(1); else mix(2);
  if (v != (-2147483647L - 1)) mix(1); else mix(2);
  if (v < 1073741824L) mix(1); else mix(2);
  if (v <= 1073741824L) mix(1); else mix(2);
  if (v > 1073741824L) mix(1); else mix(2);
  if (v >= 1073741824L) mix(1); else mix(2);
  if (v == 1073741824L) mix(1); else mix(2);
  if (v != 1073741824L) mix(1); else mix(2);
  if (v < -1073741824L) mix(1); else mix(2);
  if (v <= -1073741824L) mix(1); else mix(2);
  if (v > -1073741824L) mix(1); else mix(2);
  if (v >= -1073741824L) mix(1); else mix(2);
  if (v == -1073741824L) mix(1); else mix(2);
  if (v != -1073741824L) mix(1); else mix(2);
  if (v < 1073741823L) mix(1); else mix(2);
  if (v <= 1073741823L) mix(1); else mix(2);
  if (v > 1073741823L) mix(1); else mix(2);
  if (v >= 1073741823L) mix(1); else mix(2);
  if (v == 1073741823L) mix(1); else mix(2);
  if (v != 1073741823L) mix(1); else mix(2);
  if (v < -1073741825L) mix(1); else mix(2);
  if (v <= -1073741825L) mix(1); else mix(2);
  if (v > -1073741825L) mix(1); else mix(2);
  if (v >= -1073741825L) mix(1); else mix(2);
  if (v == -1073741825L) mix(1); else mix(2);
  if (v != -1073741825L) mix(1); else mix(2);
}
void none(u32 v) {
  if (v < 0UL) mix(1); else mix(2);
  if (v <= 0UL) mix(1); else mix(2);
  if (v > 0UL) mix(1); else mix(2);
  if (v >= 0UL) mix(1); else mix(2);
  if (v == 0UL) mix(1); else mix(2);
  if (v != 0UL) mix(1); else mix(2);
  if (v < 1UL) mix(1); else mix(2);
  if (v <= 1UL) mix(1); else mix(2);
  if (v > 1UL) mix(1); else mix(2);
  if (v >= 1UL) mix(1); else mix(2);
  if (v == 1UL) mix(1); else mix(2);
  if (v != 1UL) mix(1); else mix(2);
  if (v < 4294967295UL) mix(1); else mix(2);
  if (v <= 4294967295UL) mix(1); else mix(2);
  if (v > 4294967295UL) mix(1); else mix(2);
  if (v >= 4294967295UL) mix(1); else mix(2);
  if (v == 4294967295UL) mix(1); else mix(2);
  if (v != 4294967295UL) mix(1); else mix(2);
  if (v < 2UL) mix(1); else mix(2);
  if (v <= 2UL) mix(1); else mix(2);
  if (v > 2UL) mix(1); else mix(2);
  if (v >= 2UL) mix(1); else mix(2);
  if (v == 2UL) mix(1); else mix(2);
  if (v != 2UL) mix(1); else mix(2);
  if (v < 65535UL) mix(1); else mix(2);
  if (v <= 65535UL) mix(1); else mix(2);
  if (v > 65535UL) mix(1); else mix(2);
  if (v >= 65535UL) mix(1); else mix(2);
  if (v == 65535UL) mix(1); else mix(2);
  if (v != 65535UL) mix(1); else mix(2);
  if (v < 65536UL) mix(1); else mix(2);
  if (v <= 65536UL) mix(1); else mix(2);
  if (v > 65536UL) mix(1); else mix(2);
  if (v >= 65536UL) mix(1); else mix(2);
  if (v == 65536UL) mix(1); else mix(2);
  if (v != 65536UL) mix(1); else mix(2);
  if (v < 65537UL) mix(1); else mix(2);
  if (v <= 65537UL) mix(1); else mix(2);
  if (v > 65537UL) mix(1); else mix(2);
  if (v >= 65537UL) mix(1); else mix(2);
  if (v == 65537UL) mix(1); else mix(2);
  if (v != 65537UL) mix(1); else mix(2);
  if (v < 4294901760UL) mix(1); else mix(2);
  if (v <= 4294901760UL) mix(1); else mix(2);
  if (v > 4294901760UL) mix(1); else mix(2);
  if (v >= 4294901760UL) mix(1); else mix(2);
  if (v == 4294901760UL) mix(1); else mix(2);
  if (v != 4294901760UL) mix(1); else mix(2);
  if (v < 4294901761UL) mix(1); else mix(2);
  if (v <= 4294901761UL) mix(1); else mix(2);
  if (v > 4294901761UL) mix(1); else mix(2);
  if (v >= 4294901761UL) mix(1); else mix(2);
  if (v == 4294901761UL) mix(1); else mix(2);
  if (v != 4294901761UL) mix(1); else mix(2);
  if (v < 2147483647UL) mix(1); else mix(2);
  if (v <= 2147483647UL) mix(1); else mix(2);
  if (v > 2147483647UL) mix(1); else mix(2);
  if (v >= 2147483647UL) mix(1); else mix(2);
  if (v == 2147483647UL) mix(1); else mix(2);
  if (v != 2147483647UL) mix(1); else mix(2);
  if (v < 2147483648UL) mix(1); else mix(2);
  if (v <= 2147483648UL) mix(1); else mix(2);
  if (v > 2147483648UL) mix(1); else mix(2);
  if (v >= 2147483648UL) mix(1); else mix(2);
  if (v == 2147483648UL) mix(1); else mix(2);
  if (v != 2147483648UL) mix(1); else mix(2);
  if (v < 1073741824UL) mix(1); else mix(2);
  if (v <= 1073741824UL) mix(1); else mix(2);
  if (v > 1073741824UL) mix(1); else mix(2);
  if (v >= 1073741824UL) mix(1); else mix(2);
  if (v == 1073741824UL) mix(1); else mix(2);
  if (v != 1073741824UL) mix(1); else mix(2);
  if (v < 3221225472UL) mix(1); else mix(2);
  if (v <= 3221225472UL) mix(1); else mix(2);
  if (v > 3221225472UL) mix(1); else mix(2);
  if (v >= 3221225472UL) mix(1); else mix(2);
  if (v == 3221225472UL) mix(1); else mix(2);
  if (v != 3221225472UL) mix(1); else mix(2);
  if (v < 1073741823UL) mix(1); else mix(2);
  if (v <= 1073741823UL) mix(1); else mix(2);
  if (v > 1073741823UL) mix(1); else mix(2);
  if (v >= 1073741823UL) mix(1); else mix(2);
  if (v == 1073741823UL) mix(1); else mix(2);
  if (v != 1073741823UL) mix(1); else mix(2);
  if (v < 3221225471UL) mix(1); else mix(2);
  if (v <= 3221225471UL) mix(1); else mix(2);
  if (v > 3221225471UL) mix(1); else mix(2);
  if (v >= 3221225471UL) mix(1); else mix(2);
  if (v == 3221225471UL) mix(1); else mix(2);
  if (v != 3221225471UL) mix(1); else mix(2);
}
u8 above(s32 v) { return v > 0; }
u8 below(s32 v) { return v < -0x10000L; }
u8 left(s32 v) { return 0 < v; }
void widen(s16 a, s8 b) { s32 x = a, y = b; mixl(x); mixl(y); mixl(x + y); if (x < y) mix(3); }
void widen_sum(s16 a, s16 b) { s32 x = (s16)(a - b); s32 y = (s16)(a & b); mixl(x); mixl(y); }

void move(void) { u8 i; for (i = 0; i < 5; i++) { all[i].x += all[i].dx; all[i].y -= all[i].dy; } }
void turn(void) { u8 i; for (i = 0; i < 5; i++) { all[i].dx = all[i].dy - all[i].dx; all[i].dy ^= all[i].x; } }
void one(body *b, body *c) { b->x += c->dx; c->y = b->y | c->x; b->dx = b->dx & 0xff00ffL; }
void cross(u8 i, u8 j) { all[i].x = all[j].y; all[i].y = all[j].x - all[i].dx; }
void globals(void) { total += other; other = total; total = other - all[1].x; bits = (u32)total ^ (u32)other; }
void both(u8 i) { if (all[i].x < all[i].y) mix(5); if (all[i].x == all[at].x) mix(6); if (total > all[i].dx) mix(7); if (all[i].dy != other) mix(8); }

point less(point a, point b) { point d; d.x = a.x - b.x; d.y = a.y - b.y; return d; }
u16 near_to(u8 i, u8 j) {
  point d = less(points[i], points[j]);
  s16 x = d.x >> 8, y = d.y >> 8;
  u8 low = (u8)d.x, high = (u8)((u32)d.y >> 24), second = (u8)(d.x >> 8), third = (u8)(d.y >> 16);
  mix((u16)x); mix((u16)y); mix(low); mix(high); mix(second); mix(third); mix((u16)(d.x >> 16));
  return (u16)(x + y);
}
void pieces(s32 v) {
  parts p;
  p.l = v;
  mix(p.w[0]); mix(p.w[1]); mix(p.b[0]); mix(p.b[1]); mix(p.b[2]); mix(p.b[3]);
  p.b[1] = 7;
  mixl(p.l);
}

int main(void) {
  u8 i, j;
  sum = 1;
  for (i = 0; i < 20; i++) signs(values[i]);
  CHECK(sum == 39726u);
  for (i = 0; i < 20; i++) none((u32)values[i]);
  CHECK(sum == 42481u);
  for (i = 0; i < 20; i++) { mix(above(values[i])); mix(below(values[i])); mix(left(values[i])); }
  CHECK(sum == 21989u);
  for (i = 0; i < 20; i++) { widen((s16)values[i], (s8)(values[i] >> 4)); widen_sum((s16)values[i], (s16)(values[i] >> 12)); }
  CHECK(sum == 38122u);
  for (i = 0; i < 5; i++) { all[i].x = values[i]; all[i].y = values[i + 5]; all[i].dx = values[i + 10]; all[i].dy = values[i + 15]; }
  move(); turn(); move();
  one(&all[0], &all[3]); one(&all[2], &all[2]);
  cross(1, 4); cross(3, 3);
  total = 0x1fff0L; other = 0x2abcdL;
  globals();
  for (i = 0; i < 5; i++) { mixl(all[i].x); mixl(all[i].y); mixl(all[i].dx); mixl(all[i].dy); }
  mixl(total); mixl(other); mixl((s32)bits);
  CHECK(sum == 34114u);
  at = 2;
  for (i = 0; i < 5; i++) both(i);
  CHECK(sum == 5088u);
  for (i = 0; i < 6; i++) { points[i].x = values[i * 3] >> 1; points[i].y = values[i * 3 + 1] >> 1; }
  for (i = 0; i < 6; i++) for (j = 0; j < 6; j++) mix(near_to(i, j));
  CHECK(sum == 53411u);
  for (i = 0; i < 20; i++) pieces(values[i]);
  CHECK(sum == 38699u);
  return 0;
}
