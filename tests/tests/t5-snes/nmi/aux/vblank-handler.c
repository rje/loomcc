#include "loomcc-test.h"
volatile u16 ticks, nmi_sum;
static u16 b[8] = {100, 200, 300, 400, 500, 600, 700, 800};
u16 weigh(u16 *p) {
  u16 t[8], i, s = 0;
  for (i = 0; i < 8; i++) t[i] = p[i];
  for (i = 0; i < 8; i++) s += t[i] * (i + 1);
  return s;
}
void on_vblank(void) { ticks++; nmi_sum = weigh(b); }
