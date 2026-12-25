// #pragma pack, as 816-tcc has it.
// loomcc-do: run
// loomcc-int: 16
#include "loomcc-test.h"

struct loose { u8 a; u16 b; u8 c; u32 d; };
#pragma pack(1)
struct tight { u8 a; u16 b; u8 c; u32 d; u8 *e; u8 f; };
union either { u8 a; struct tight t; };
#pragma pack()
struct loose_again { u8 a; u16 b; struct tight t; };
#pragma pack(push, 2)
struct two { u8 a; u32 b; u8 c; };
#pragma pack(push, 1)
struct one { u8 a; u32 b; u8 c; };
#pragma pack(pop)
struct two_again { u8 a; u32 b; u8 c; };
#pragma pack(pop)
struct last { u8 a; u32 b; u8 c; };

static struct tight list[3] = {{1, 0x203, 4, 0x5060708, 0, 9}, {11, 12, 13, 14, 0, 15}};

int main(void) {
  struct tight *p = &list[2];
  u8 *b = (u8 *)list;
  CHECK(sizeof(struct loose) == 12 && sizeof(struct tight) == 13 && sizeof(union either) == 13);
  CHECK(sizeof(struct two) == 8 && sizeof(struct one) == 6 && sizeof(struct two_again) == 8 && sizeof(struct last) == 12);
  CHECK(sizeof list == 39 && (u8 *)&((struct loose_again *)b)->t - b == 4);
  CHECK(b[0] == 1 && b[1] == 3 && b[2] == 2 && b[3] == 4 && b[4] == 8 && b[7] == 5 && b[12] == 9 && b[13] == 11 && b[14] == 12);
  *p = list[0];
  p->b++;
  p->d += list[1].d;
  p->e = b;
  p->f = 77;
  CHECK(b[26] == 1 && b[27] == 4 && b[28] == 2 && b[30] == 22 && b[38] == 77 && *p->e == 1);
  return 0;
}
