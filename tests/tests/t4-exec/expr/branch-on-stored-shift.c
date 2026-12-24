// loomcc-do: run
// loomcc-int: agnostic
// loomcc-note: F40: F38 again, through a store
// The shifted value is stored and then tested. The reload after the store
// was removed as redundant, but the branch needed its flags: the last ones
// set were those of the shift loop's counter, always zero.
#include "loomcc-test.h"
static volatile u16 vn;
u16 g;
u16 left(u16 n) { g = (u16)(1u << n); if (g) return 7; return 9; }
u16 right(u16 n, u16 m) { g = (u16)(m >> n); if (g == 0) return 7; return 9; }
int main(void) {
  vn = 3; CHECK(left(vn) == 7 && g == 8);
  vn = 0; CHECK(left(vn) == 7 && g == 1);
  vn = 2; CHECK(right(vn, 0x100) == 9 && g == 0x40);
  vn = 9; CHECK(right(vn, 0x100) == 7 && g == 0);
  return 0;
}
