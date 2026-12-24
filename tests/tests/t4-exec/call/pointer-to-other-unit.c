// loomcc-do: run
// loomcc-int: 16
// loomcc-extra-sources: parts/reverse-sum.c
// loomcc-note: F43
// This file takes the address of a function another file defines. The call
// through the pointer was not seen to reach it, so its static frame shared
// memory with main's. (No CHECK here: a call to code outside the program is
// assumed to reach every function, which hides the bug.)
#include "loomcc-test.h"
extern u16 reverse_sum(u16 *p);
static u16 a[8] = {1, 2, 3, 4, 5, 6, 7, 8};
static u16 (*volatile fp)(u16 *) = reverse_sum;
int main(void) {
  u16 t[8], i, s;
  for (i = 0; i < 8; i++) t[i] = a[i];
  s = fp(a);
  if (s != 36) return 1;
  for (i = 0; i < 8; i++) if (t[i] != i + 1) return 2;
  return 0;
}
