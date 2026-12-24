// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-ref: tcc-rom
// loomcc-tcc-sources: parts/tcc-u32.c
// PVSnesLib's u32 is `unsigned long long`: 32 bits in 816-tcc. Layout,
// arguments, results and arithmetic agree with it.
#include "loomcc-test.h"
typedef unsigned long long U32;
typedef signed long long S32;
struct R { u8 a; U32 score; u8 b; S32 delta; };
struct R shared;
unsigned tcc_size(void);
U32 tcc_add(U32 x, u8 k, U32 y);
void tcc_fill(struct R *r);
u8 tcc_calls_unit(void);
U32 unit_mix(U32 x, S32 y) { return x * 3 + y * 3; }
int main(void) {
  volatile U32 top = 0xffffffffu;
  CHECK(sizeof(U32) == 4 && tcc_size() == sizeof(struct R));
  tcc_fill(&shared);
  CHECK(shared.a == 1 && shared.score == 123456 && shared.b == 2 && shared.delta == -70000);
  CHECK(tcc_add(70000, 9, 80000) == 150009);
  CHECK(tcc_calls_unit());
  CHECK((U32)(top + 1) == 0 && shared.score / 1000 == 123 && shared.delta >> 4 == -4375);
  return 0;
}
