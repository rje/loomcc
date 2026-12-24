// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: tcc-rom
// loomcc-skip-mode: ir
// loomcc-note: F42
// The VBlank handler and the main loop reach the same helper, both through
// a function pointer: the handler must still run its own copy.
#include "loomcc-test.h"
void nmiSet(void (*vblankRoutine)(void));
static volatile u16 ticks;
static u16 a[8] = {1, 2, 3, 4, 5, 6, 7, 8}, b[8] = {100, 200, 300, 400, 500, 600, 700, 800};
static u16 weigh(u16 *p) {
  u16 t[8], i, s = 0;
  for (i = 0; i < 8; i++) t[i] = p[i];
  for (i = 0; i < 8; i++) s += t[i] * (i + 1);
  return s;
}
static u16 (*volatile hook)(u16 *) = weigh;
static volatile u16 nmi_sum;
static void on_vblank(void) { ticks++; nmi_sum = hook(b); }
int main(void) {
  u16 i;
  nmiSet(on_vblank);
  *LT_ADDR(volatile u8, 0x4200) = 0x80;          /* NMI on */
  while (ticks < 20)
    for (i = 0; i < 50; i++) CHECK(hook(a) == 204);
  *LT_ADDR(volatile u8, 0x4200) = 0x00;
  CHECK(nmi_sum == 20400);
  return 0;
}
