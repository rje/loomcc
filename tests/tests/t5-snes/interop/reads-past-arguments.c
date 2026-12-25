// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-ref:
// loomcc-skip-mode: own
// PVSnesLib's setModeHdmaGradient reads its argument one byte too high (F55).
// It writes pairs of a line count and a brightness, the first of which is the
// argument.
#include "loomcc-test.h"
void setModeHdmaGradient(u8 maxLevels);
extern u8 HDMATable16[];
int main(void) {
  volatile u8 n = 13;
  setModeHdmaGradient(n);
  CHECK(HDMATable16[0] == 14 && HDMATable16[1] == 13);
  setModeHdmaGradient(7);
  CHECK(HDMATable16[0] == 14 && HDMATable16[1] == 7);
  return 0;
}
