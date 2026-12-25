// loomcc-do: run
// loomcc-int: agnostic
// Signed 32-bit numbers shifted right by one and two keep their sign.
// loomcc-ref-diverges: tcc-rom [tcc-shift-of-result] 816-tcc takes the sign from A, which does not hold the high word
#include "loomcc-test.h"
i32 a = -1000, b = 0x00800000;
int main(void) {
  CHECK(a >> 1 == -500);
  CHECK(a >> 2 == -250);
  CHECK(a >> 3 == -125);
  CHECK(b >> 1 == 0x00400000);
  CHECK(b >> 2 == 0x00200000);
  return 0;
}
