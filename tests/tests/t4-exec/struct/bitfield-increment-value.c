// loomcc-do: run
// loomcc-int: agnostic
// The value of ++ and -- on a bit-field is the field's new or old value.
// loomcc-ref-diverges: tcc-rom [tcc-bitfield-increment] 816-tcc extracts the field from the result twice
#include "loomcc-test.h"
struct flags { u16 a : 5, shake : 3, warned : 1, level : 4, beaten : 3; } field;
int main(void) {
  u8 n = 0;
  field.level = 1;
  if (++field.level == 2) n = 1;
  CHECK(field.level == 2);
  CHECK(n == 1);
  CHECK(field.level++ == 2);
  CHECK(--field.level == 2);
  CHECK(field.a == 0 && field.shake == 0 && field.warned == 0 && field.beaten == 0);
  return 0;
}
