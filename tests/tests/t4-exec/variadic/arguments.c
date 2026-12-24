// loomcc-do: run
// loomcc-int: agnostic
// loomcc-ref: host, tcc-rom
// loomcc-note: F36: functions with variable arguments of every kind.
#include "loomcc-test.h"
#include <stdarg.h>
struct pair { i16 a; i16 b; };
struct odd { char c[3]; };
static int sum(int n, ...) {
  va_list ap;
  int s = 0;
  va_start(ap, n);
  while (n-- > 0) s += va_arg(ap, int);
  va_end(ap);
  return s;
}
int mixed(const char *kinds, ...) {
  va_list ap;
  int ok = 1;
  va_start(ap, kinds);
  for (; *kinds; kinds++) {
    switch (*kinds) {
    case 'i': ok &= va_arg(ap, int) == -5; break;
    case 'l': ok &= va_arg(ap, long) == 0x12345678L; break;
    case 's': { const char *s = va_arg(ap, const char *); ok &= s[0] == 'h' && s[1] == 'i' && s[2] == 0; break; }
    case 'p': { struct pair p = va_arg(ap, struct pair); ok &= p.a == 7 && p.b == 8; break; }
    case 'o': { struct odd o = va_arg(ap, struct odd); ok &= o.c[0] == 1 && o.c[2] == 3; break; }
    default: ok = 0;
    }
  }
  va_end(ap);
  return ok;
}
/* The list handed on, used twice and copied. */
static int vsum(int n, va_list ap) {
  va_list again;
  int s = 0, i;
  va_copy(again, ap);
  for (i = 0; i < n; i++) s += va_arg(ap, int);
  for (i = 0; i < n; i++) s += 10 * va_arg(again, int);
  va_end(again);
  return s;
}
static int twice(int n, ...) {
  va_list ap;
  int s;
  va_start(ap, n);
  s = vsum(n, ap);
  va_end(ap);
  return s;
}
static struct pair ends(char first, ...) {
  va_list ap;
  struct pair p;
  va_start(ap, first);
  p.a = first;
  p.b = va_arg(ap, int);
  va_end(ap);
  return p;
}
static int depth(int n, ...) { /* recursion, and a call as an argument */
  va_list ap;
  int x, y;
  va_start(ap, n);
  x = va_arg(ap, int);
  if (n == 0) return x;
  y = depth(n - 1, x + 1, 99);
  x = va_arg(ap, int);
  va_end(ap);
  return y + x;
}
int main(void) {
  struct pair p = {7, 8};
  struct odd o = {{1, 2, 3}};
  int (*volatile indirect)(int, ...) = sum;
  struct pair e;
  char small = 3;
  CHECK(sum(0) == 0);
  CHECK(sum(3, 1, 20, 300) == 321);
  CHECK(sum(2, small, sum(2, 5, 6)) == 14);
  CHECK(indirect(4, 1, 2, 3, 4) == 10);
  CHECK(mixed(""));
  CHECK(mixed("ilsi", -5, 0x12345678L, "hi", -5));
  CHECK(mixed("pioil", p, -5, o, -5, 0x12345678L));
  CHECK(twice(3, 1, 2, 3) == 66);
  e = ends(-4, 1000);
  CHECK(e.a == -4 && e.b == 1000);
  CHECK(depth(3, 1, 2) == 4 + 99 + 99 + 2);
  return 0;
}
