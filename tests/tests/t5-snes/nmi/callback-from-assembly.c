// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-nmi: everywhere
// loomcc-asm-sources: parts/nmi-hook.asm
// loomcc-xfail: F45: assembly has one name for a C function, so both contexts run one copy
// The handler calls assembly that calls back into a C function the main
// program uses too.
#include "loomcc-test.h"
void nmiSet(void (*vblankRoutine)(void));
void hook(void);
static volatile u16 n;
u16 deep(u16 a, u16 b) { u16 v[8]; u16 i, r = 0; for (i = 0; i < 8; i++) { v[(i * b) & 7] = (u16)(a * i + b); n++; } for (i = 0; i < 8; i++) r = (u16)(r * 3u + v[i]); return r; }
void from_asm(void) { deep(n, 3); }
static void on_vblank(void) { hook(); }
int main(void) {
  u16 a;
  nmiSet(on_vblank);
  a = deep(3, 5);
  CHECK(a == 30908u);
  return 0;
}
