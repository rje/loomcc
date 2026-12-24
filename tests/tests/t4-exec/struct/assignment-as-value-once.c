// loomcc-do: run
// loomcc-int: agnostic
// loomcc-note: the target of a structure assignment used as a value is evaluated once.
#include "loomcc-test.h"
struct pair { int a, b; };
static struct pair table[4];
static int calls;
static int next(void) { return calls++; }
static int total(struct pair p) { return p.a + p.b; }
int main(void) {
  struct pair v = {3, 4}, copy;
  struct pair *p = table;
  CHECK(total(*p++ = v) == 7);
  CHECK(p == table + 1);
  copy = table[next()] = v;
  CHECK(calls == 1 && copy.b == 4);
  CHECK((table[next()] = v).a == 3);
  CHECK(calls == 2 && table[1].b == 4 && table[2].a == 0);
  return 0;
}
