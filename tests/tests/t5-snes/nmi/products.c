// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// loomcc-skip-mode: ir
// 32-bit products in a VBlank handler and in the main loop. The handler may not
// use the multiplier, which could be at work for the main loop.
#include "loomcc-test.h"
void nmiSet(void (*vblankRoutine)(void));
typedef short s16;
typedef long s32;
static volatile u16 ticks;
static volatile s32 of_signed;
static volatile u32 of_unsigned, of_longs;
static volatile s16 a = -1234, b = 567;
static volatile u16 c = 0xfedc, d = 0x8765;
static void on_vblank(void) {
  ticks++;
  of_signed = (s32)a * b;
  of_unsigned = (u32)c * d;
  of_longs = of_unsigned * (u32)of_signed;
}
int main(void) {
  u16 i = 0;
  s16 bad = 0;
  nmiSet(on_vblank);
  *LT_ADDR(volatile u8, 0x4200) = 0x80;          /* NMI on */
  while (ticks < 20) {
    if ((s32)a * (s16)c != 360328L) bad |= 1;
    if ((u32)c * (u16)b != 0x2347944UL) bad |= 2;
    i++;
  }
  *LT_ADDR(volatile u8, 0x4200) = 0x00;
  CHECK(bad == 0);
  CHECK(i > 20);
  CHECK(of_signed == -699678L);
  CHECK(of_unsigned == 0x86ca90ccUL);
  CHECK(of_longs == (u32)(0x86ca90ccUL * (u32)-699678L));
  return 0;
}
