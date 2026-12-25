// What a test has read is read again behind it, unless it may have changed;
// and an operand in memory is read after the other one is made.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

struct spark {
  i16 x, y;
  i8 vx, vy;
  u8 life, kind;
};
static struct spark sparks[16];
static u8 lives[8];
static u16 words[8], seen, base = 1000;
static i16 pad;

__attribute__((noinline)) static void tick(void) {
  u8 i;
  for (i = 0; i < 16; i++) {
    struct spark *s = &sparks[i];
    if (!s->life) continue;
    s->x += s->vx;
    s->y += s->vy;
    if (!(--s->life & 3) && s->vy < 5) s->vy++;
  }
}
__attribute__((noinline)) static void change(u8 k) { lives[k] = 99, words[k] = 9999; }
__attribute__((noinline)) static u16 over_call(u8 k) {
  u8 v = lives[k];
  if (v) {
    change(k);
    return v;
  }
  return 1;
}
__attribute__((noinline)) static u16 over_store(u8 k, u16 *p) {
  u16 v = words[k];
  if (v > 5) {
    *p = 3;
    return v + 1;
  }
  return 0;
}
__attribute__((noinline)) static u16 own_store(u8 k) {
  u8 v = lives[k];
  if (v) {
    lives[k] = 0;
    seen = v;
    return v * 2;
  }
  return 7;
}
__attribute__((noinline)) static u16 other_index(u8 k) {
  u16 v = words[k];
  if (v & 1) {
    k++;
    words[k] = v;
    if (v & 2) return v + words[k];
  }
  return k;
}
__attribute__((noinline)) static u16 both_ways(u8 k) {
  u16 v = words[k];
  if (v < 100) return v + 1;
  if (v < 200) return v + 2;
  return v - 1;
}
__attribute__((noinline)) static u16 around(u8 n) {
  u16 s = 0;
  u8 i, v = lives[0];
  if (v) {
    for (i = 0; i < n; i++) {
      s += v;
      lives[0]++;
    }
  }
  return s;
}

// The first operand is loaded first, and may be changed by what follows.
__attribute__((noinline)) static u16 order(u8 k, i8 *p) {
  u16 s = base;
  u16 t = base + (p[k] >> 1);
  s -= *p * 3;
  return s ^ t;
}
__attribute__((noinline)) static i16 less(u8 k) { return pad - (i16)(words[k & 7] >> 3); }
__attribute__((noinline)) static i16 taken(u8 k) { return (i16)(words[k & 7] * 5) - pad; }
__attribute__((noinline)) static u16 changed_between(u8 k) {
  u16 s = base;
  base = k;
  return s + (u16)(words[k] * 2);
}
__attribute__((noinline)) static u8 bytes(u8 k) { return lives[k] + (u8)(lives[k ^ 1] << 2 ^ 5); }

int main(void) {
  static i8 some[4] = {-9, 100, -128, 5};
  u8 i;
  for (i = 0; i < 16; i++) sparks[i].x = i * 100, sparks[i].y = -i, sparks[i].vx = i - 8, sparks[i].vy = 4 - i % 3, sparks[i].life = i % 5, sparks[i].kind = 0x80;
  tick();
  tick();
  CHECK(sparks[0].x == 0 && sparks[0].life == 0 && sparks[0].vy == 4);
  CHECK(sparks[4].x == 392 && sparks[4].y == 2 && sparks[4].life == 2 && sparks[4].vy == 3);
  CHECK(sparks[1].x == 93 && sparks[1].life == 0 && sparks[1].vy == 4 && sparks[1].y == 2);
  CHECK(sparks[15].x == 1500 && sparks[15].kind == 0x80 && sparks[14].x == 1412 && sparks[14].y == -10);
  for (i = 0; i < 8; i++) lives[i] = i * 3, words[i] = i * 50 + 1;
  CHECK(over_call(0) == 1 && over_call(2) == 6 && lives[2] == 99 && words[2] == 9999);
  CHECK(over_store(3, &words[3]) == 152 && words[3] == 3 && over_store(3, &seen) == 0 && over_store(4, &seen) == 202 && seen == 3);
  CHECK(own_store(1) == 6 && lives[1] == 0 && seen == 3 && own_store(1) == 7);
  words[5] = 255;
  CHECK(other_index(5) == 510 && words[6] == 255 && other_index(4) == 5 && words[5] == 201);
  words[0] = 0, words[1] = 150, words[2] = 200;
  CHECK(both_ways(0) == 1 && both_ways(1) == 152 && both_ways(2) == 199);
  lives[0] = 0;
  CHECK(around(3) == 0);
  lives[0] = 10;
  CHECK(around(3) == 30 && lives[0] == 13);
  CHECK(order(1, some) == ((1000 + 27) ^ 1050) && order(2, some) == ((1000 + 27) ^ (1000 - 64)));
  pad = -20;
  CHECK(less(2) == -45 && taken(1) == 770);
  CHECK(changed_between(2) == 1400 && base == 2);
  lives[2] = 200, lives[3] = 70;
  CHECK(bytes(2) == (u8)(200 + (u8)(280 ^ 5)) && bytes(3) == (u8)(70 + (u8)(800 ^ 5)));
  return 0;
}
