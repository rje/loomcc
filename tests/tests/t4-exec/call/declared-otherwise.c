// loomcc-do: run
// loomcc-int: 16
// loomcc-extra-sources: parts/defined-so.c
// loomcc-options: -w
// loomcc-ref-diverges: tcc-rom 816-tcc passes what the call says, and the function reads something else
// loomcc-ref-diverges: host16 undefined there
// No header: these calls do not say what the functions are.
#include "loomcc-test.h"
int pool_at();
int main(void) {
  volatile u16 two = 2, big = 0x1234;
  extern u8 pool[8];
  CHECK(pool_at(two) - (int)&pool[0] == 2);
  CHECK(times_70000(two) == (int)140000L == 1);
  CHECK(low_byte(big) == 0x34);
  CHECK(first_of_two(big, 0) == 0x1234);
  count_up(two, big, 5);
  count_up();
  CHECK(counted() == 2);
  CHECK(steps_down(&pool[1], two) == 1);
  return 0;
}
