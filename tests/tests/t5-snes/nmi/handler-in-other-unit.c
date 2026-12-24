// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: tcc-rom
// loomcc-skip-mode: ir
// loomcc-extra-sources: parts/vblank-handler.c
// loomcc-note: F44
// nmiSet() is called here, but the handler is defined in another file, as in
// most games: it is an interrupt root all the same.
#include "loomcc-test.h"
void nmiSet(void (*vblankRoutine)(void));
extern volatile u16 ticks, nmi_sum;
void on_vblank(void);
u16 weigh(u16 *p);
static u16 a[8] = {1, 2, 3, 4, 5, 6, 7, 8};
int main(void) {
  u16 i;
  nmiSet(on_vblank);
  *LT_ADDR(volatile u8, 0x4200) = 0x80;          /* NMI on */
  while (ticks < 20)
    for (i = 0; i < 50; i++) CHECK(weigh(a) == 204);
  *LT_ADDR(volatile u8, 0x4200) = 0x00;
  CHECK(nmi_sum == 20400);
  return 0;
}
