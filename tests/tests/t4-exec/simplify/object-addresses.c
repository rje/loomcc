// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// An object's address is never null, a pointer that may be null is still
// looked at; negation; bytes copied from one place to another.
#include "loomcc-test.h"
typedef struct { u8 kind, x, y, hp; u16 id; } thing;
thing things[4];
u8 used;
const thing kinds[3] = {{1, 2, 3, 4, 500}, {5, 6, 7, 8, 900}, {250, 251, 252, 253, 65000}};

static thing *reserve(void) {
  if (used >= 4) return 0;
  return &things[used++];
}
u8 spawn(const thing *from) {
  thing *t = reserve();
  if (t == 0) return 0;
  t->hp = from->hp; t->kind = from->x; t->x = from->kind; t->y = from->y; t->id = from->id;
  return 1;
}
thing *maybe(u8 which) { return which < 4 ? &things[which] : (thing *)0; }
thing *walk(u8 kind) {
  thing *t = things, *last = 0;
  u8 i;
  for (i = 0; i < 4; i++, t++) { if (!t) return 0; if (t->kind == kind) last = t; }
  return last;
}
u8 is_null(thing *p) { return p == 0; }
u8 local(void) { thing a; thing *p = &a; a.hp = 3; return p ? p->hp : 9; }
int negate(int x) { return -x; }
int one_less(int x) { return 1 - x; }
int minus_one(int x) { return -1 - x; }
u8 beyond(int x, u8 width) { return x <= -(int)width; }
int of_sum(int a, int b) { return -(a + b); }
int of_sum1(int a, int b) { return 1 - (a ^ b); }
u8 copied[8];
void copy(const u8 *a, const u8 *b, u8 i) { copied[i] = a[3]; copied[i + 1] = b[2]; copied[i + 2] = a[i]; copied[i + 3] = *b; }
u16 kept(const u8 *a) { u8 v = a[1]; copied[0] = v; return v + 1; }

int main(void) {
  u8 i;
  static const u8 text[4] = {0x81, 0x92, 0xa3, 0xb4};
  for (i = 0; i < 3; i++) CHECK(spawn(&kinds[i]) == 1);
  CHECK(spawn(kinds) == 1);
  CHECK(spawn(kinds) == 0 && used == 4);
  for (i = 0; i < 3; i++)
    CHECK(things[i].kind == kinds[i].x && things[i].x == kinds[i].kind && things[i].y == kinds[i].y && things[i].hp == kinds[i].hp && things[i].id == kinds[i].id);
  CHECK(maybe(3) == things + 3 && maybe(4) == 0);
  CHECK(walk(2) == things + 3 && walk(6) == things + 1 && walk(77) == 0);
  CHECK(is_null(0) == 1 && is_null(things) == 0 && is_null(maybe(9)) == 1);
  CHECK(local() == 3);
  CHECK(negate(5) == -5 && negate(-300) == 300 && negate(0) == 0);
  CHECK(one_less(5) == -4 && one_less(-255) == 256 && minus_one(5) == -6 && minus_one(-1) == 0);
  CHECK(beyond(-16, 16) == 1 && beyond(-15, 16) == 0 && beyond(0, 0) == 1 && beyond(-255, 255) == 1);
  CHECK(of_sum(3, 4) == -7 && of_sum(-3, 3) == 0 && of_sum1(3, 5) == -5);
  copy(text, text + 1, 1);
  CHECK(copied[1] == 0xb4 && copied[2] == 0xb4 && copied[3] == 0x92 && copied[4] == 0x92 && copied[0] == 0 && copied[5] == 0);
  CHECK(kept(text) == 0x93 && copied[0] == 0x92);
  return 0;
}
