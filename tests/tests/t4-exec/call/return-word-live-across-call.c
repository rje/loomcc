// loomcc-do: run
// loomcc-int: agnostic
// loomcc-note: F41
// A function other code can call also writes its result to tcc__r0 ($00).
// reset() uses no other direct-page word, and its callers were told it
// changes none, so the loop counter lived in $00 and the loop never ended.
#include "loomcc-test.h"
u16 a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, b0, b1, b2, b3, b4, b5, b6, b7, b8, b9, n;
u16 reset(void) {
  a0 = 1; a1 = 2; a2 = 3; a3 = 4; a4 = 5; a5 = 6; a6 = 7; a7 = 8; a8 = 9; a9 = 10;
  b0 = 11; b1 = 12; b2 = 13; b3 = 14; b4 = 15; b5 = 16; b6 = 17; b7 = 18; b8 = 19; b9 = 20;
  a0 = b1; a1 = b2; a2 = b3; a3 = b4; a4 = b5;
  return 0;
}
int main(void) {
  u16 i;
  for (i = 0; i < 5; i++) { reset(); n += i; reset(); }
  CHECK(n == 10 && a4 == 16);
  return 0;
}
