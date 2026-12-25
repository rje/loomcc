// loomcc-do: run
// loomcc-int: agnostic
// A negative value divided by a power of two rounds to zero, whatever made it.
// loomcc-ref-diverges: tcc-rom [tcc-opt-lost-flags] 816-opt drops the load whose flags a branch needs
#include "loomcc-test.h"
u8 h, a = 1;
u16 heading;
static i16 turn(void) { return (i8)((u8)(heading >> 8) - a) / 4; }
int main(void) {
  CHECK((i8)(h - a) == -1);
  CHECK((i8)(h - a) / 4 == 0);
  CHECK((i8)(h - a) / 2 == 0);
  CHECK(turn() == 0);
  a = 9;
  CHECK(turn() == -2);
  return 0;
}
