// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16 tcc-rom
// A signed byte compared once with a constant, from a parameter and from
// memory, as a branch and as a value: some of it is only a look at a bit.
#include "loomcc-test.h"
typedef signed char s8;
typedef unsigned char u8;
typedef unsigned short u16;
typedef struct { u8 kind; s8 life; u8 rest; } unit;

unit units[12];
u8 bits[8] = {0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff};
u16 sum;
static void mix(u8 v) { sum = (u16)((sum << 1 | sum >> 15) ^ v); }

void a0(u8 i) { if (units[i].life < -128) mix(1); else mix(2); }
u8 b0(s8 v) { return v < -128; }
void a1(u8 i) { if (units[i].life <= -128) mix(1); else mix(2); }
u8 b1(s8 v) { return v <= -128; }
void a2(u8 i) { if (units[i].life > -128) mix(1); else mix(2); }
u8 b2(s8 v) { return v > -128; }
void a3(u8 i) { if (units[i].life >= -128) mix(1); else mix(2); }
u8 b3(s8 v) { return v >= -128; }
void a4(u8 i) { if (units[i].life < -127) mix(1); else mix(2); }
u8 b4(s8 v) { return v < -127; }
void a5(u8 i) { if (units[i].life <= -127) mix(1); else mix(2); }
u8 b5(s8 v) { return v <= -127; }
void a6(u8 i) { if (units[i].life > -127) mix(1); else mix(2); }
u8 b6(s8 v) { return v > -127; }
void a7(u8 i) { if (units[i].life >= -127) mix(1); else mix(2); }
u8 b7(s8 v) { return v >= -127; }
void a8(u8 i) { if (units[i].life < -2) mix(1); else mix(2); }
u8 b8(s8 v) { return v < -2; }
void a9(u8 i) { if (units[i].life <= -2) mix(1); else mix(2); }
u8 b9(s8 v) { return v <= -2; }
void a10(u8 i) { if (units[i].life > -2) mix(1); else mix(2); }
u8 b10(s8 v) { return v > -2; }
void a11(u8 i) { if (units[i].life >= -2) mix(1); else mix(2); }
u8 b11(s8 v) { return v >= -2; }
void a12(u8 i) { if (units[i].life < -1) mix(1); else mix(2); }
u8 b12(s8 v) { return v < -1; }
void a13(u8 i) { if (units[i].life <= -1) mix(1); else mix(2); }
u8 b13(s8 v) { return v <= -1; }
void a14(u8 i) { if (units[i].life > -1) mix(1); else mix(2); }
u8 b14(s8 v) { return v > -1; }
void a15(u8 i) { if (units[i].life >= -1) mix(1); else mix(2); }
u8 b15(s8 v) { return v >= -1; }
void a16(u8 i) { if (units[i].life < 0) mix(1); else mix(2); }
u8 b16(s8 v) { return v < 0; }
void a17(u8 i) { if (units[i].life <= 0) mix(1); else mix(2); }
u8 b17(s8 v) { return v <= 0; }
void a18(u8 i) { if (units[i].life > 0) mix(1); else mix(2); }
u8 b18(s8 v) { return v > 0; }
void a19(u8 i) { if (units[i].life >= 0) mix(1); else mix(2); }
u8 b19(s8 v) { return v >= 0; }
void a20(u8 i) { if (units[i].life < 1) mix(1); else mix(2); }
u8 b20(s8 v) { return v < 1; }
void a21(u8 i) { if (units[i].life <= 1) mix(1); else mix(2); }
u8 b21(s8 v) { return v <= 1; }
void a22(u8 i) { if (units[i].life > 1) mix(1); else mix(2); }
u8 b22(s8 v) { return v > 1; }
void a23(u8 i) { if (units[i].life >= 1) mix(1); else mix(2); }
u8 b23(s8 v) { return v >= 1; }
void a24(u8 i) { if (units[i].life < 2) mix(1); else mix(2); }
u8 b24(s8 v) { return v < 2; }
void a25(u8 i) { if (units[i].life <= 2) mix(1); else mix(2); }
u8 b25(s8 v) { return v <= 2; }
void a26(u8 i) { if (units[i].life > 2) mix(1); else mix(2); }
u8 b26(s8 v) { return v > 2; }
void a27(u8 i) { if (units[i].life >= 2) mix(1); else mix(2); }
u8 b27(s8 v) { return v >= 2; }
void a28(u8 i) { if (units[i].life < 100) mix(1); else mix(2); }
u8 b28(s8 v) { return v < 100; }
void a29(u8 i) { if (units[i].life <= 100) mix(1); else mix(2); }
u8 b29(s8 v) { return v <= 100; }
void a30(u8 i) { if (units[i].life > 100) mix(1); else mix(2); }
u8 b30(s8 v) { return v > 100; }
void a31(u8 i) { if (units[i].life >= 100) mix(1); else mix(2); }
u8 b31(s8 v) { return v >= 100; }
void a32(u8 i) { if (units[i].life < 126) mix(1); else mix(2); }
u8 b32(s8 v) { return v < 126; }
void a33(u8 i) { if (units[i].life <= 126) mix(1); else mix(2); }
u8 b33(s8 v) { return v <= 126; }
void a34(u8 i) { if (units[i].life > 126) mix(1); else mix(2); }
u8 b34(s8 v) { return v > 126; }
void a35(u8 i) { if (units[i].life >= 126) mix(1); else mix(2); }
u8 b35(s8 v) { return v >= 126; }
void a36(u8 i) { if (units[i].life < 127) mix(1); else mix(2); }
u8 b36(s8 v) { return v < 127; }
void a37(u8 i) { if (units[i].life <= 127) mix(1); else mix(2); }
u8 b37(s8 v) { return v <= 127; }
void a38(u8 i) { if (units[i].life > 127) mix(1); else mix(2); }
u8 b38(s8 v) { return v > 127; }
void a39(u8 i) { if (units[i].life >= 127) mix(1); else mix(2); }
u8 b39(s8 v) { return v >= 127; }
void clear_bits(u8 n) { bits[n >> 1] &= (u8)~(3 << ((n & 1) << 1)); }
void swap_bits(u8 n, u8 m) { bits[n] = (u8)(bits[n] ^ bits[m] | 1 << m); }
u8 alive(void) { u8 i, n = 0; for (i = 0; i < 12; i++) if (units[i].life > 0) n++; return n; }

int main(void) {
  u8 i;
  static const s8 lives[12] = {-128, -127, -2, -1, 0, 1, 2, 99, 100, 101, 126, 127};
  for (i = 0; i < 12; i++) { units[i].kind = 0x80; units[i].rest = (u8)(i & 1 ? 0xff : 0); units[i].life = lives[i]; }
  sum = 1;
  for (i = 0; i < 12; i++) {
    a0(i); mix(b0(units[i].life));
    a1(i); mix(b1(units[i].life));
    a2(i); mix(b2(units[i].life));
    a3(i); mix(b3(units[i].life));
    a4(i); mix(b4(units[i].life));
    a5(i); mix(b5(units[i].life));
    a6(i); mix(b6(units[i].life));
    a7(i); mix(b7(units[i].life));
    a8(i); mix(b8(units[i].life));
    a9(i); mix(b9(units[i].life));
    a10(i); mix(b10(units[i].life));
    a11(i); mix(b11(units[i].life));
    a12(i); mix(b12(units[i].life));
    a13(i); mix(b13(units[i].life));
    a14(i); mix(b14(units[i].life));
    a15(i); mix(b15(units[i].life));
    a16(i); mix(b16(units[i].life));
    a17(i); mix(b17(units[i].life));
    a18(i); mix(b18(units[i].life));
    a19(i); mix(b19(units[i].life));
    a20(i); mix(b20(units[i].life));
    a21(i); mix(b21(units[i].life));
    a22(i); mix(b22(units[i].life));
    a23(i); mix(b23(units[i].life));
    a24(i); mix(b24(units[i].life));
    a25(i); mix(b25(units[i].life));
    a26(i); mix(b26(units[i].life));
    a27(i); mix(b27(units[i].life));
    a28(i); mix(b28(units[i].life));
    a29(i); mix(b29(units[i].life));
    a30(i); mix(b30(units[i].life));
    a31(i); mix(b31(units[i].life));
    a32(i); mix(b32(units[i].life));
    a33(i); mix(b33(units[i].life));
    a34(i); mix(b34(units[i].life));
    a35(i); mix(b35(units[i].life));
    a36(i); mix(b36(units[i].life));
    a37(i); mix(b37(units[i].life));
    a38(i); mix(b38(units[i].life));
    a39(i); mix(b39(units[i].life));
  }
  CHECK(sum == 27757u);
  CHECK(alive() == 7);
  for (i = 0; i < 11; i += 3) clear_bits(i);
  CHECK(bits[0] == 252 && bits[1] == 243 && bits[2] == 255 && bits[3] == 252 && bits[4] == 243 && bits[5] == 255 && bits[6] == 255 && bits[7] == 255);
  swap_bits(0, 1); swap_bits(5, 0); swap_bits(7, 6);
  CHECK(bits[0] == 15 && bits[1] == 243 && bits[2] == 255 && bits[3] == 252 && bits[4] == 243 && bits[5] == 241 && bits[6] == 255 && bits[7] == 64);
  return 0;
}
