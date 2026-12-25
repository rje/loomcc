// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-ref: tcc-rom
// A loop that can only end when something outside it changes memory keeps its
// loads (F58): here the vertical blanking flag, through a pointer that the
// compiler knows nothing about.
#include "loomcc-test.h"
static __attribute__((noinline)) u16 wait(u8 *flag, u8 was) {
  while ((*flag & 0x80) == was) ;
  return 1;
}
int main(void) {
  CHECK(wait((u8 *)0x4212, 0x80) == 1);
  CHECK(wait((u8 *)0x4212, 0) == 1);
  CHECK(wait((u8 *)0x4212, 0x80) == 1);
  return 0;
}
