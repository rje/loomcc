// loomcc-do: run
// loomcc-int: agnostic
// loomcc-note: F49
// Two dense switches that leave to the same block for other values.
#include "loomcc-test.h"
static int pick(int a, int b) {
  switch (a) {
  case 0: return 10;
  case 1: return 11;
  case 2: return 12;
  case 3: return 13;
  case 4:
    switch (b) {
    case 5: return 25;
    case 6: return 26;
    case 7: return 27;
    case 8: return 28;
    default: goto other;
    }
  default: goto other;
  }
other:
  return -1;
}
int main(void) {
  volatile int i;
  for (i = 0; i < 4; i++) CHECK(pick(i, 0) == 10 + i);
  for (i = 5; i < 9; i++) CHECK(pick(4, i) == 20 + i);
  CHECK(pick(4, 4) == -1 && pick(4, 9) == -1 && pick(5, 5) == -1 && pick(-1, 5) == -1);
  return 0;
}
