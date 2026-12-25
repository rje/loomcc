// loomcc-do: run
// loomcc-int: agnostic
// Copying the first member of a global copies that member, and nothing of
// what follows it.
#include "loomcc-test.h"
struct vec { i32 x, y; };
struct view { struct vec at; i16 a, b; };
struct car { struct vec at; u32 time; u8 on; };
struct view view = { { 1, 2 }, 30, 40 };
struct car car = { { 100000, -5 }, 0xffffffff, 7 };
static struct vec list[3];
int main(void) {
  view.at = car.at;
  CHECK(view.at.x == 100000 && view.at.y == -5);
  CHECK(view.a == 30 && view.b == 40);
  list[1].x = 9;
  list[0] = car.at;
  CHECK(list[0].y == -5 && list[1].x == 9);
  return 0;
}
