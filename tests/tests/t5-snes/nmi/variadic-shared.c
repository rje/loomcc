// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: tcc-rom
// loomcc-skip-mode: ir
// A function with variable arguments called by the main loop and by the
// VBlank handler that interrupts it.
#include "loomcc-test.h"
#include <stdarg.h>
void nmiSet(void (*vblankRoutine)(void));
static volatile u16 ticks;
static volatile u16 bad;
static u16 total(u16 n, ...) {
  va_list ap;
  u16 s = 0;
  va_start(ap, n);
  while (n--) s = (u16)(s * 3u + va_arg(ap, unsigned));
  va_end(ap);
  return s;
}
static void on_vblank(void) {
  ticks++;
  if (total(4, 1, 2, 3, 4) != 58) bad = 1;
}
int main(void) {
  u16 i;
  nmiSet(on_vblank);
  *LT_ADDR(volatile u8, 0x4200) = 0x80;
  while (ticks < 20) {
    for (i = 0; i < 100; i++) CHECK(total(3, i, 5, 6) == (u16)(i * 9u + 21u));
  }
  *LT_ADDR(volatile u8, 0x4200) = 0x00;
  CHECK(!bad);
  return 0;
}
