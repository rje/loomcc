#include "loomcc-test.h"
u16 reverse_sum(u16 *p) {
  u16 t[8], i, s = 0;
  for (i = 0; i < 8; i++) t[i] = p[7 - i];
  for (i = 0; i < 8; i++) s += t[i];
  return s;
}
