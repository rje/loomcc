// loomcc-do: run
// loomcc-int: agnostic
// A signed result shifted right by one.
// loomcc-ref-diverges: tcc-rom [tcc-shift-of-result] 816-tcc takes the sign from A, which no longer holds the result
#include "loomcc-test.h"
i16 v;
static i16 minus(i16 x) { v++; return -x; }
int main(void) {
  i16 r = minus(-100) >> 1;
  CHECK(r == 50);
  r = minus(100) >> 1;
  CHECK(r == -50);
  r = minus(32767) >> 1;
  CHECK(r == -16384);
  return 0;
}
