// loomcc-do: run
// loomcc-int: agnostic
// loomcc-ref: tcc-rom
// What 816-tcc takes and C does not, used by PVSnesLib's examples.
#include "loomcc-test.h"
static u8 table[8];
struct Obj { u8 xpos[3]; } obj, *o = &obj;
static u8 angle = 255;
last(u8 x) { return x + 1; }   // loomcc-warning: no return type
int main(void) {
  u16 *p;
  *(u16 *)&(table + 1) = 0x0201;   // loomcc-warning: is not C
  p = (u16 *)&(o->xpos + 1);   // loomcc-warning: is not C
  *p = 0x0403;
  CHECK(table[0] == 0 && table[1] == 1 && table[2] == 2 && table[3] == 0);
  CHECK(obj.xpos[0] == 0 && obj.xpos[1] == 3 && obj.xpos[2] == 4);
  ++(u8)angle;   // loomcc-warning: not an lvalue
  CHECK(angle == 0);
  --(u8)angle;   // loomcc-warning: not an lvalue
  CHECK(angle == 255 && last(4) == 5);
  return 0;
}

// An array declared as a header of another PVSnesLib version has it.
extern unsigned short keys[2];
extern unsigned short keys[5]; // loomcc-warning: another size
char five_keys[sizeof keys == 10 ? 1 : -1];
extern unsigned short keys[2]; // loomcc-warning: another size
char still_five[sizeof keys == 10 ? 1 : -1];
