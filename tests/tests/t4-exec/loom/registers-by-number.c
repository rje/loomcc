// Hardware registers by a number that is computed, as those of a DMA channel;
// the halves of a pointer; and counting down to nothing.
// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir (there are no registers)
#include "loomcc-test.h"

#define REG(a) (*(volatile u8 *)(a))
#define REGW(a) (*(volatile u16 *)(a))

static const u8 from[5] = {1, 2, 3, 4, 5};
static struct job {
  u16 at;
  const u8 *from;
  u16 n;
} jobs[2] = {{0x1234, from + 1, 3}, {0x4321, from, 5}};

__attribute__((noinline)) static void set(u8 channel, const u8 *from, u16 n) {
  REG(0x4300 + channel * 16) = 1;
  REG(0x4301 + channel * 16) = 0x18;
  *(volatile u32 *)(0x4302 + channel * 16) = (u32)from;
  REGW(0x4305 + channel * 16) = n;
}
__attribute__((noinline)) static u8 get(u8 channel, u8 which) { return REG(0x4300 + channel * 16 + which); }
__attribute__((noinline)) static u8 around(u16 more) { return REG(0x4300 + more); }
__attribute__((noinline)) static void job(u8 k) {
  REGW(0x4372) = (u16)jobs[k].from;
  REG(0x4374) = (u32)jobs[k].from >> 16;
  REGW(0x4375) = jobs[k].n;
}
__attribute__((noinline)) static u16 rounds(u16 n) {
  u16 k = 0;
  while (n--) k += 3;
  return k + n;
}
__attribute__((noinline)) static u16 byte_rounds(u8 n) {
  u16 k = 0;
  while (n--) k += 3;
  return k + n;
}
__attribute__((noinline)) static u16 crc(const u8 *p, u16 n) {
  u16 c = 0xffff;
  u8 k;
  while (n--) {
    c ^= (u16)*p++ << 8;
    for (k = 0; k < 8; k++) c = c & 0x8000 ? c << 1 ^ 0x1021 : c << 1;
  }
  return c;
}
__attribute__((noinline)) static u8 sign(u16 v) { return (v & 0x8000) != 0; }
__attribute__((noinline)) static u8 no_sign(u16 v) { return !(v & 0x8000); }

int main(void) {
  u8 k;
  for (k = 2; k < 8; k++) set(k, from + k, 0x100 * k + 5);
  CHECK(REG(0x4340) == 1 && REG(0x4341) == 0x18 && REGW(0x4342) == (u16)(from + 4) && REG(0x4344) == (u8)((u32)from >> 16));
  CHECK(REGW(0x4345) == 0x405 && REGW(0x4375) == 0x705 && REGW(0x4325) == 0x205);
  CHECK(get(3, 6) == 3 && get(7, 1) == 0x18);
  REG(0x43) = 77;
  CHECK(around(0x36) == 3 && around(0xbd43u) == 77);
  job(1);
  CHECK(REGW(0x4372) == (u16)from && REG(0x4374) == (u8)((u32)from >> 16) && REGW(0x4375) == 5);
  CHECK(rounds(5) == 14 && rounds(0) == 0xffff && byte_rounds(200) == 855 && byte_rounds(0) == 255);
  CHECK(crc((const u8 *)"123456789", 9) == 0x29b1 && crc(from, 0) == 0xffff);
  CHECK(sign(0x8000) && !sign(0x7fff) && no_sign(0) && !no_sign(0xffff));
  return 0;
}
