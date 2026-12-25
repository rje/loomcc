// Indexes that are a sum of the counter and something else, stepped along; and
// pointers and counters that step after their old value was used.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static u16 map[32 * 32];
static u8 bytes[256];
static u16 seen;

__attribute__((noinline)) static void box(u8 x, u8 y, u8 w, u8 h, u16 t) {
  u8 i, j;
  for (j = 0; j < h; j++)
    for (i = 0; i < w; i++) map[(y + j) * 32 + x + i] = t;
}
__attribute__((noinline)) static u16 back(u16 from, u8 n) {
  u16 s = 0;
  i16 i;
  for (i = n; i > 0; i--) s = s * 3 + map[from - i];
  return s;
}
__attribute__((noinline)) static u16 two(u16 a, u16 b, u8 n) {
  u16 s = 0, i;
  for (i = 0; i < n; i += 3) s += map[a + i] ^ map[b + i] ^ map[a + i + 1];
  return s;
}
__attribute__((noinline)) static u16 three(u16 a, u16 b, u16 c, u8 n) {
  u16 s = 0, i;
  for (i = 0; i < n; i++) s += map[a + i] - map[b + i] + bytes[c + i];
  return s;
}
__attribute__((noinline)) static u16 as_well(u16 a, u8 n) {
  u16 s = 0, i;
  for (i = 0; i < n; i++) s += map[a + i] * (a + i);
  return s;
}
__attribute__((noinline)) static u16 steps_first(u16 a, u8 n) {
  u16 s = 0, i = 0;
  while (i < n) {
    u16 at = a + i;
    i++;
    s += map[at] + map[a + i];
  }
  return s;
}
__attribute__((noinline)) static u16 put(u16 at, const char *s) {
  while (*s) map[at++] = 0x2000 | *s++;
  return at;
}
__attribute__((noinline)) static void put_only(u16 at, const char *s) {
  while (*s) map[at++] = 0x100 | *s++;
}
__attribute__((noinline)) static u16 old_and_new(u16 *p) {
  u16 *q = p++;
  u16 a = *p;
  return *q * 16 + a + (p - q);
}
__attribute__((noinline)) static u16 kept(u16 n) {
  u16 old = n++;
  seen = n;
  return old + map[old];
}
__attribute__((noinline)) static u8 copy(u8 *to, const u8 *from) {
  u8 n = 0;
  do
    n++;
  while ((*to++ = *from++));
  return n;
}
__attribute__((noinline)) static u16 useless(u8 n) {
  u16 a = 0, b = 1, k;
  for (k = 0; k < n; k++) {
    a += 3;
    b = b * 2 + 1;
  }
  return b;
}

// Neighbours in a loop: the distance is part of the address.
__attribute__((noinline)) static void left(void) {
  u8 i;
  for (i = 0; i < 255; i++) bytes[i] = bytes[i + 1];
}
__attribute__((noinline)) static void left_n(u8 n) {
  u8 i;
  for (i = 0; i < n; i++) bytes[i] = bytes[i + 1];
}
__attribute__((noinline)) static void right(void) {
  u8 i;
  for (i = 255; i > 0; i--) bytes[i] = bytes[i - 1];
}
__attribute__((noinline)) static u16 pairs(u16 n) {
  u16 i, s = 0;
  for (i = 1; i < n; i++) s = s * 3 + (map[i] - map[i - 1]) * (map[i + 1] ^ i);
  return s;
}
__attribute__((noinline)) static u16 pairs_signed(i16 n) {
  i16 i;
  u16 s = 0;
  for (i = 1; i < n; i += 2) s = s * 3 + map[i] - map[i - 1];
  return s;
}
__attribute__((noinline)) static u16 around(u16 n) {
  u16 i, s = 0;
  u8 passes = 0;
  // (Goes past the end of 16 bits and on from the start.)
  for (i = 2; i < n; i += 0x4001) {
    s = s * 3 + map[(u16)(i - 2) & 1023];
    if (++passes == 9) break;
  }
  return s;
}
__attribute__((noinline)) static void digits(u16 v) {
  u8 i;
  for (i = 5; i; i--) {
    bytes[i] = v % 10;
    v /= 10;
  }
}
__attribute__((noinline)) static u16 by_two(void) {
  u8 i;
  u16 s = 0;
  for (i = 10; i != 0; i -= 2) s = s * 3 + bytes[i - 2] + i;
  return s;
}
__attribute__((noinline)) static u16 wraps(void) {
  u8 i;
  u16 s = 0;
  for (i = 10; i != 0; i -= 6) s += bytes[i];
  return s;
}

int main(void) {
  u16 k, n = 0;
  box(3, 2, 5, 4, 7);
  box(31, 31, 1, 1, 9);
  box(0, 0, 0, 5, 1);
  box(0, 0, 5, 0, 1);
  for (k = 0; k < 1024; k++) n += map[k] == 7;
  CHECK(n == 20 && map[2 * 32 + 3] == 7 && map[5 * 32 + 7] == 7 && map[5 * 32 + 8] == 0 && map[1 * 32 + 3] == 0);
  CHECK(map[1023] == 9 && map[0] == 0);
  for (k = 0; k < 1024; k++) map[k] = k * 5;
  for (k = 0; k < 256; k++) bytes[k] = k;
  CHECK(back(10, 3) == ((35 * 3) + 40) * 3 + 45 && back(1024, 1) == 5115);
  CHECK(two(8, 100, 7) == (u16)((40 ^ 500 ^ 45) + (55 ^ 515 ^ 60) + (70 ^ 530 ^ 75)));
  CHECK(three(100, 50, 200, 4) == 1000 + 200 + 201 + 202 + 203);
  CHECK(as_well(10, 3) == 500 + 605 + 720);
  CHECK(steps_first(10, 3) == 50 + 55 + 55 + 60 + 60 + 65);
  CHECK(put(40, "az") == 42 && map[40] == (0x2000 | 'a') && map[41] == (0x2000 | 'z') && map[42] == 210);
  put_only(1022, "ok");
  CHECK(map[1022] == (0x100 | 'o') && map[1023] == (0x100 | 'k'));
  CHECK(old_and_new(map + 3) == 15 * 16 + 20 + 1);
  CHECK(kept(6) == 36 && seen == 7);
  CHECK(copy(bytes + 100, (const u8 *)"four") == 5 && bytes[103] == 'r' && bytes[104] == 0 && bytes[105] == 105);
  CHECK(useless(4) == 31);
  for (k = 0; k < 256; k++) bytes[k] = k;
  left();
  CHECK(bytes[0] == 1 && bytes[254] == 255 && bytes[255] == 255 && bytes[100] == 101);
  left_n(3);
  left_n(0);
  CHECK(bytes[0] == 2 && bytes[2] == 4 && bytes[3] == 4 && bytes[4] == 5);
  right();
  CHECK(bytes[0] == 2 && bytes[1] == 2 && bytes[2] == 3 && bytes[4] == 4 && bytes[255] == 255 && bytes[200] == 200);
  for (k = 0; k < 1024; k++) map[k] = k * k;
  CHECK(pairs(4) == ((4 ^ 1) * 3 + 3 * (9 ^ 2)) * 3 + 5 * (16 ^ 3) && pairs(1) == 0 && pairs(0) == 0);
  CHECK(pairs_signed(4) == 1 * 3 + 5 && pairs_signed(-3) == 0 && pairs_signed(5) == 8);
  CHECK(around(0xffff) == 9796u && around(3) == 0);
  digits(40961u);
  CHECK(bytes[0] == 2 && bytes[1] == 4 && bytes[2] == 0 && bytes[3] == 9 && bytes[4] == 6 && bytes[5] == 1);
  for (k = 0; k < 256; k++) bytes[k] = k;
  CHECK(by_two() == (((18 * 3 + 14) * 3 + 10) * 3 + 6) * 3 + 2 && wraps() == 10936);
  return 0;
}
