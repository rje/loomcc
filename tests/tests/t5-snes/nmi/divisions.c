// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
// loomcc-skip-mode: ir
// Divisions in a VBlank handler, which may not use the divider that could be
// at work for the main loop, and in the main loop.
#include "loomcc-test.h"
void nmiSet(void (*vblankRoutine)(void));
static const u32 values[] = { 1, 7, 0xff, 0x100, 0x3e8, 0x7fff, 0x8001, 0xffff, 0x10000, 0x54321, 0x80000001, 0xffffffff };
#define N (sizeof values / sizeof values[0])
static volatile u16 done, bad;
static u16 i, k;
static u16 wrong(u32 a, u32 b) {
  u32 q = a / b, r = a % b;
  u16 x = (u16)a, y = (u16)b;
  if (r >= b || q * b + r != a || q > a) return 1;
  if (y && ((x % y) >= y || (u16)(x / y) * y + x % y != x)) return 1;
  return 0;
}
static void on_vblank(void) {
  if (done) return;
  if (wrong(values[i], values[k])) bad++;
  if (++k == N) { k = 0; if (++i == N) done = 1; }
}
int main(void) {
  u16 a = 0, b = 0, failed = 0;
  nmiSet(on_vblank);
  *LT_ADDR(volatile u8, 0x4200) = 0x80;          /* NMI on */
  while (!done) {
    failed |= wrong(values[a], values[b]);
    if (++b == N) { b = 0; if (++a == N) a = 0; }
  }
  *LT_ADDR(volatile u8, 0x4200) = 0x00;
  CHECK(bad == 0);
  CHECK(failed == 0);
  return 0;
}
