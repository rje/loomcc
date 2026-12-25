// Whole products of two words, of a word and a byte, and only their bits 8 to
// 23 (what a number with 8 bits after the point wants), against products made
// by adding.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static const u16 some[] = {0, 1, 2, 0x7f, 0x80, 0xff, 0x100, 0x101, 0x1ff, 0x3c5a, 0x7f80, 0x7fff,
                           0x8000, 0x8001, 0x80ff, 0xa53c, 0xfeff, 0xff00, 0xff01, 0xff80, 0xffff};
#define SOME (sizeof some / sizeof *some)

__attribute__((noinline)) static u32 slowly(u32 a, u32 b) {
  u32 sum = 0;
  while (b) {
    if (b & 1) sum += a;
    a <<= 1;
    b >>= 1;
  }
  return sum;
}
__attribute__((noinline)) static i32 ss(i16 a, i16 b) { return (i32)a * b; }
__attribute__((noinline)) static u32 uu(u16 a, u16 b) { return (u32)a * b; }
__attribute__((noinline)) static i32 sb(i16 a, u8 b) { return (i32)a * b; }
__attribute__((noinline)) static u32 bu(u8 a, u16 b) { return (u32)a * b; }
__attribute__((noinline)) static i16 ss8(i16 a, i16 b) { return (i32)a * b >> 8; }
__attribute__((noinline)) static u16 uu8(u16 a, u16 b) { return (u32)a * b >> 8; }
__attribute__((noinline)) static i16 sb8(i16 a, u8 b) { return (i32)a * b >> 8; }
__attribute__((noinline)) static u16 ub8(u16 a, u8 b) { return (u32)a * b >> 8; }
__attribute__((noinline)) static i16 by_200(i16 a) { return (i32)a * 200 >> 8; }
__attribute__((noinline)) static i16 by_less(i16 a) { return (i32)a * -300 >> 8; }
__attribute__((noinline)) static u8 low_of_it(i16 a, i16 b) { return (i32)a * b >> 8; }
__attribute__((noinline)) static i16 twice(i16 a, i16 b) {
  i32 p = (i32)a * b;
  return (i16)(p >> 8) ^ (i16)p;
}
__attribute__((noinline)) static i16 turned(i16 x, i16 y, i16 c, i16 s) {
  return (i16)((i32)x * c >> 8) - (i16)((i32)y * s >> 8);
}

int main(void) {
  u8 i, k;
  for (i = 0; i < SOME; i++) {
    u16 a = some[i];
    u32 wide = (i32)(i16)a;
    CHECK(by_200(a) == (i16)(slowly(wide, 200) >> 8));
    CHECK(by_less(a) == (i16)(slowly(wide, (u32)-300l) >> 8));
    for (k = 0; k < SOME; k++) {
      u16 b = some[k];
      u32 sp = slowly(wide, (i32)(i16)b), up = slowly(a, b), sbp = slowly(wide, b & 255), ubp = slowly(a, b & 255);
      CHECK((u32)ss(a, b) == sp && uu(a, b) == up && (u32)sb(a, b) == sbp && bu(b, a) == ubp);
      CHECK((u16)ss8(a, b) == (u16)(sp >> 8) && uu8(a, b) == (u16)(up >> 8));
      CHECK((u16)sb8(a, b) == (u16)(sbp >> 8) && ub8(a, b) == (u16)(ubp >> 8));
      CHECK(low_of_it(a, b) == (u8)(sp >> 8) && (u16)twice(a, b) == ((u16)(sp >> 8) ^ (u16)sp));
    }
  }
  CHECK(turned(1000, -700, 181, 181) == 707 + 495);
  return 0;
}
