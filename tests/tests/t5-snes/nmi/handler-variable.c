// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-nmi: everywhere
// loomcc-skip-mode: own
// The handler put into PVSnesLib's nmi_handler without nmiSet().
#include "loomcc-test.h"
extern void *nmi_handler;
static volatile u16 n;
static u16 deep(u16 a, u16 b) {
  u16 v[8]; u16 i, r = 0;
  for (i = 0; i < 8; i++) { v[(i * b) & 7] = (u16)(a * i + b); n++; }
  for (i = 0; i < 8; i++) r = (u16)(r * 3u + v[i]);
  return r;
}
static void on_vblank(void) { deep(n, 3); }
int main(void) {
  /* 24-bit stores are not atomic: $4200 is still 0 here, only injected NMIs come */
  nmi_handler = on_vblank;
  CHECK(deep(3, 5) == 30908u);
  CHECK(deep(3, 5) == 30908u);
  return 0;
}
