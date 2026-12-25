// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// Products: by numbers (sums and differences of shifts, or the multiplier) and
// of bytes and words in every combination, against sums.
#include "loomcc-test.h"
static u16 slow(u16 a, u16 b) { u16 s = 0; while (b) { if (b & 1) s += a; a <<= 1; b >>= 1; } return s; }
static const u16 by[] = {3, 5, 6, 7, 9, 11, 13, 14, 15, 21, 23, 27, 29, 31, 37, 43, 45, 53, 55, 59, 60, 63, 77, 85, 91, 93, 107, 109, 111, 117, 119, 120, 123, 127, 147, 171, 173, 181, 187, 213, 219, 223, 231, 239, 247, 251, 255, 257, 341, 495, 511, 771, 1000, 1023, 3855, 4095, 21845, 28662, 32767, 32769u, 43690u, 56797u, 61166u, 65279u, 65520u, 65521u, 65534u, 65535u};
u16 word(u8 which, u16 x) {
  switch (which) {
  case 0: return x * 3u;
  case 1: return x * 5u;
  case 2: return x * 6u;
  case 3: return x * 7u;
  case 4: return x * 9u;
  case 5: return x * 11u;
  case 6: return x * 13u;
  case 7: return x * 14u;
  case 8: return x * 15u;
  case 9: return x * 21u;
  case 10: return x * 23u;
  case 11: return x * 27u;
  case 12: return x * 29u;
  case 13: return x * 31u;
  case 14: return x * 37u;
  case 15: return x * 43u;
  case 16: return x * 45u;
  case 17: return x * 53u;
  case 18: return x * 55u;
  case 19: return x * 59u;
  case 20: return x * 60u;
  case 21: return x * 63u;
  case 22: return x * 77u;
  case 23: return x * 85u;
  case 24: return x * 91u;
  case 25: return x * 93u;
  case 26: return x * 107u;
  case 27: return x * 109u;
  case 28: return x * 111u;
  case 29: return x * 117u;
  case 30: return x * 119u;
  case 31: return x * 120u;
  case 32: return x * 123u;
  case 33: return x * 127u;
  case 34: return x * 147u;
  case 35: return x * 171u;
  case 36: return x * 173u;
  case 37: return x * 181u;
  case 38: return x * 187u;
  case 39: return x * 213u;
  case 40: return x * 219u;
  case 41: return x * 223u;
  case 42: return x * 231u;
  case 43: return x * 239u;
  case 44: return x * 247u;
  case 45: return x * 251u;
  case 46: return x * 255u;
  case 47: return x * 257u;
  case 48: return x * 341u;
  case 49: return x * 495u;
  case 50: return x * 511u;
  case 51: return x * 771u;
  case 52: return x * 1000u;
  case 53: return x * 1023u;
  case 54: return x * 3855u;
  case 55: return x * 4095u;
  case 56: return x * 21845u;
  case 57: return x * 28662u;
  case 58: return x * 32767u;
  case 59: return x * 32769u;
  case 60: return x * 43690u;
  case 61: return x * 56797u;
  case 62: return x * 61166u;
  case 63: return x * 65279u;
  case 64: return x * 65520u;
  case 65: return x * 65521u;
  case 66: return x * 65534u;
  case 67: return x * 65535u;
  }
  return 0;
}
u16 byte(u8 which, u8 x) {
  switch (which) {
  case 0: return x * 3u;
  case 1: return x * 5u;
  case 2: return x * 6u;
  case 3: return x * 7u;
  case 4: return x * 9u;
  case 5: return x * 11u;
  case 6: return x * 13u;
  case 7: return x * 14u;
  case 8: return x * 15u;
  case 9: return x * 21u;
  case 10: return x * 23u;
  case 11: return x * 27u;
  case 12: return x * 29u;
  case 13: return x * 31u;
  case 14: return x * 37u;
  case 15: return x * 43u;
  case 16: return x * 45u;
  case 17: return x * 53u;
  case 18: return x * 55u;
  case 19: return x * 59u;
  case 20: return x * 60u;
  case 21: return x * 63u;
  case 22: return x * 77u;
  case 23: return x * 85u;
  case 24: return x * 91u;
  case 25: return x * 93u;
  case 26: return x * 107u;
  case 27: return x * 109u;
  case 28: return x * 111u;
  case 29: return x * 117u;
  case 30: return x * 119u;
  case 31: return x * 120u;
  case 32: return x * 123u;
  case 33: return x * 127u;
  case 34: return x * 147u;
  case 35: return x * 171u;
  case 36: return x * 173u;
  case 37: return x * 181u;
  case 38: return x * 187u;
  case 39: return x * 213u;
  case 40: return x * 219u;
  case 41: return x * 223u;
  case 42: return x * 231u;
  case 43: return x * 239u;
  case 44: return x * 247u;
  case 45: return x * 251u;
  case 46: return x * 255u;
  case 47: return x * 257u;
  case 48: return x * 341u;
  case 49: return x * 495u;
  case 50: return x * 511u;
  case 51: return x * 771u;
  case 52: return x * 1000u;
  case 53: return x * 1023u;
  case 54: return x * 3855u;
  case 55: return x * 4095u;
  case 56: return x * 21845u;
  case 57: return x * 28662u;
  case 58: return x * 32767u;
  case 59: return x * 32769u;
  case 60: return x * 43690u;
  case 61: return x * 56797u;
  case 62: return x * 61166u;
  case 63: return x * 65279u;
  case 64: return x * 65520u;
  case 65: return x * 65521u;
  case 66: return x * 65534u;
  case 67: return x * 65535u;
  }
  return 0;
}
u8 low(u8 which, u8 x) {
  switch (which) {
  case 0: return (u8)(x * 3u);
  case 1: return (u8)(x * 5u);
  case 2: return (u8)(x * 6u);
  case 3: return (u8)(x * 7u);
  case 4: return (u8)(x * 9u);
  case 5: return (u8)(x * 11u);
  case 6: return (u8)(x * 13u);
  case 7: return (u8)(x * 14u);
  case 8: return (u8)(x * 15u);
  case 9: return (u8)(x * 21u);
  case 10: return (u8)(x * 23u);
  case 11: return (u8)(x * 27u);
  case 12: return (u8)(x * 29u);
  case 13: return (u8)(x * 31u);
  case 14: return (u8)(x * 37u);
  case 15: return (u8)(x * 43u);
  case 16: return (u8)(x * 45u);
  case 17: return (u8)(x * 53u);
  case 18: return (u8)(x * 55u);
  case 19: return (u8)(x * 59u);
  case 20: return (u8)(x * 60u);
  case 21: return (u8)(x * 63u);
  case 22: return (u8)(x * 77u);
  case 23: return (u8)(x * 85u);
  case 24: return (u8)(x * 91u);
  case 25: return (u8)(x * 93u);
  case 26: return (u8)(x * 107u);
  case 27: return (u8)(x * 109u);
  case 28: return (u8)(x * 111u);
  case 29: return (u8)(x * 117u);
  case 30: return (u8)(x * 119u);
  case 31: return (u8)(x * 120u);
  case 32: return (u8)(x * 123u);
  case 33: return (u8)(x * 127u);
  case 34: return (u8)(x * 147u);
  case 35: return (u8)(x * 171u);
  case 36: return (u8)(x * 173u);
  case 37: return (u8)(x * 181u);
  case 38: return (u8)(x * 187u);
  case 39: return (u8)(x * 213u);
  case 40: return (u8)(x * 219u);
  case 41: return (u8)(x * 223u);
  case 42: return (u8)(x * 231u);
  case 43: return (u8)(x * 239u);
  case 44: return (u8)(x * 247u);
  case 45: return (u8)(x * 251u);
  case 46: return (u8)(x * 255u);
  case 47: return (u8)(x * 257u);
  case 48: return (u8)(x * 341u);
  case 49: return (u8)(x * 495u);
  case 50: return (u8)(x * 511u);
  case 51: return (u8)(x * 771u);
  case 52: return (u8)(x * 1000u);
  case 53: return (u8)(x * 1023u);
  case 54: return (u8)(x * 3855u);
  case 55: return (u8)(x * 4095u);
  case 56: return (u8)(x * 21845u);
  case 57: return (u8)(x * 28662u);
  case 58: return (u8)(x * 32767u);
  case 59: return (u8)(x * 32769u);
  case 60: return (u8)(x * 43690u);
  case 61: return (u8)(x * 56797u);
  case 62: return (u8)(x * 61166u);
  case 63: return (u8)(x * 65279u);
  case 64: return (u8)(x * 65520u);
  case 65: return (u8)(x * 65521u);
  case 66: return (u8)(x * 65534u);
  case 67: return (u8)(x * 65535u);
  }
  return 0;
}
u16 bb(u8 a, u8 b) { return (u16)a * b; }
u8 bbb(u8 a, u8 b) { return a * b; }
u16 bw(u8 a, u16 b) { return a * b; }
u16 wb(u16 a, u8 b) { return a * b; }
u16 ww(u16 a, u16 b) { return a * b; }
u16 masked(u16 a, u16 b) { return (a & 0xff) * (b >> 8); }
u16 sums(u8 a, u8 b, u16 c) { return a * b + b * c + (u16)(a + b) * a; }
u16 square(u8 a) { return a * a; }
u8 table[16];
u16 index(const u8 *p, u8 y, u8 width, u8 x) { return p[y * width + x] * (u16)(2 * x + 1); }
static const u16 words[] = {0, 1, 2, 3, 127, 128, 255, 256, 257, 1000, 4660, 32767, 32768u, 40000u, 65280u, 65535u};

int main(void) {
  u8 i, j;
  for (i = 0; i < 16; i++) table[i] = 255 - i;
  for (i = 0; i < sizeof by / sizeof by[0]; i++)
    for (j = 0; j < 16; j++) {
      u16 x = words[j], r = slow(x, by[i]);
      u8 b = (u8)(x ^ (x >> 8));
      CHECK(word(i, x) == r);
      r = slow(b, by[i]);
      CHECK(byte(i, b) == r && low(i, b) == (u8)r);
    }
  for (i = 0; i < 16; i++)
    for (j = 0; j < 16; j++) {
      u16 x = words[i], y = words[j];
      u8 a = (u8)x, b = (u8)y;
      CHECK(ww(x, y) == slow(x, y) && bw(a, y) == slow(a, y) && wb(x, b) == slow(x, b));
      CHECK(bb(a, b) == slow(a, b) && bbb(a, b) == (u8)slow(a, b) && masked(x, y) == slow(a, y >> 8));
      CHECK(sums(a, b, x) == (u16)(slow(a, b) + slow(b, x) + slow(a + b, a)));
      CHECK(square(a) == slow(a, a));
    }
  CHECK(index(table, 3, 4, 2) == 241 * 5);
  return 0;
}
