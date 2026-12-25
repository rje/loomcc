// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// A single bit is its own answer to "is it set?"; tests of A against numbers
// next to each other.
#include "loomcc-test.h"
volatile u16 in;
u8 flags, trace[8];
u16 out;

u8 bit0(u16 x) { return (x & 1) != 0; }
u8 not0(u16 x) { return (x & 1) == 0; }
u8 bit2(u16 x) { return (x & 4) != 0; }
u8 not3(u16 x) { return !(x & 8); }
u8 bit7(u16 x) { return !!(x & 0x80); }
u8 bit15(u16 x) { return (x & 0x8000u) != 0; }
u8 not15(u16 x) { return (x & 0x8000u) == 0; }
u8 few(u16 x) { return (x & 0x8001u) == 0; }
u8 none8(u8 x) { return x == 0; }
u8 none16(u16 x) { return x == 0; }
u16 moved(u16 x) { return ((x & 4) != 0) << 1 | ((x >> 1 & 1) != 0 ? 4 : 0) | ((x & 2) ? 0x20 : 0); }
u8 twice(u16 x) { u8 a = (x & 1) != 0, b = a == 0, c = b != 0; return (u8)(a | b << 1 | c << 2 | (!c) << 3); }
u8 layers(u16 bits) {
  u8 one = bits & 1, two = (bits >> 1) & 1, ready = (bits & 4) != 0, lit;
  lit = ready != 0 && (bits >> 8) != 0;
  if (!ready) trace[0]++;
  if (lit == 0) trace[1]++;
  return lit != 0 ? (u8)(0x11 | (one != 0 ? 2 : 0) | (two != 0 ? 4 : 0)) : 0;
}
u8 chain(u16 x) {
  if (x == 1) return 10;
  if (x == 2) return 20;
  if (x == 3) return 30;
  if (x == 9) return 90;
  if (x == 8) return 80;
  if (x == 0xffff) return 5;
  if (x == 0) return 6;
  if (x == 1000) return 7;
  return 1;
}
u8 chain8(u8 x) {
  switch (x) { case 1: return 11; case 2: return 12; case 255: return 13; case 254: return 14; case 0: return 15; }
  return x;
}
u16 used_after(u16 x) { if (x == 1) out = 5; if (x == 2) out = 6; return x + out; }
u16 used_there(u16 x) { if (x != 1) return x; out = 9; return 0; }
u16 carry(u16 x, u16 y) { if (x == 1) return x >= y; if (x >= 2) return y; return 77; }
u8 over(u8 a, u8 b) { u8 r = a; if (b) r = a; else r = 0; flags = r; return b ? r : 3; }
u16 copies(u16 x) { u16 a, b; in = x; a = in; b = a; if (a) b |= 0x100; if (a == b) b++; return a ^ b; }

int main(void) {
  u16 i;
  for (i = 0; i < 40; i++) {
    u16 x = i < 32 ? i * 37 : i << 11;
    CHECK(bit0(x) == x % 2 && not0(x) == 1 - x % 2);
    CHECK(bit2(x) == x / 4 % 2 && not3(x) == 1 - x / 8 % 2 && bit7(x) == x / 128 % 2);
    CHECK(bit15(x) == x / 32768u && not15(x) == 1 - x / 32768u);
    CHECK(few(x) == (x < 0x8000u && x % 2 == 0));
    CHECK(moved(x) == x / 4 % 2 * 2 + x / 2 % 2 * 0x24);
    CHECK(twice(x) == (x % 2 ? 9 : 6));
  }
  CHECK(none8(0) && !none8(1) && !none8(0x80) && !none8(0xff));
  CHECK(none16(0) && !none16(1) && !none16(0x8000u) && !none16(0x8001u) && !none16(0xffff) && !none16(0x100));
  CHECK(layers(0x107) == 0x17 && layers(0x105) == 0x13 && layers(0xff06) == 0x15 && layers(0x103) == 0 && layers(7) == 0);
  CHECK(trace[0] == 1 && trace[1] == 2);
  CHECK(chain(1) == 10 && chain(2) == 20 && chain(3) == 30 && chain(9) == 90 && chain(8) == 80 && chain(0xffff) == 5);
  CHECK(chain(0) == 6 && chain(1000) == 7 && chain(4) == 1 && chain(1001) == 1 && chain(0x8000u) == 1 && chain(0x101) == 1);
  CHECK(chain8(1) == 11 && chain8(2) == 12 && chain8(255) == 13 && chain8(254) == 14 && chain8(0) == 15 && chain8(3) == 3 && chain8(253) == 253);
  CHECK(used_after(1) == 6 && used_after(2) == 8 && used_after(3) == 9);
  CHECK(used_there(1) == 0 && out == 9 && used_there(2) == 2 && used_there(0) == 0);
  CHECK(carry(1, 1) == 1 && carry(1, 2) == 0 && carry(2, 5) == 5 && carry(0, 5) == 77);
  CHECK(over(7, 1) == 7 && flags == 7 && over(7, 0) == 3 && flags == 0);
  CHECK(copies(5) == 0x100 && copies(0) == 1 && copies(0x100) == 1);
  return 0;
}
