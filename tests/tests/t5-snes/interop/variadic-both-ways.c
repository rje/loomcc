// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-ref: tcc-rom
// loomcc-tcc-sources: parts/tcc-variadic.c
// Functions with variable arguments across the 816-tcc ABI, and a va_list
// handed to the other side.
#include "loomcc-test.h"
#include <stdarg.h>
int unit_sum(int n, ...) {
  va_list ap;
  int s = 0;
  va_start(ap, n);
  while (n--) s += va_arg(ap, int);
  va_end(ap);
  return s;
}
int unit_vtext(char *out, const char *fmt, va_list ap) {
  char *o = out;
  for (; *fmt; fmt++) {
    if (*fmt == '%') { const char *s = va_arg(ap, const char *); while (*s) *o++ = *s++; }
    else if (*fmt == '#') *o++ = (char)('0' + va_arg(ap, int));
    else *o++ = *fmt;
  }
  *o = 0;
  return (int)(o - out);
}
int tcc_vsum(int n, va_list ap);
int tcc_calls_unit(void);
static int forward(int n, ...) {
  va_list ap;
  int s;
  va_start(ap, n);
  s = tcc_vsum(n, ap);
  va_end(ap);
  return s;
}
int main(void) {
  CHECK(forward(4, 1, 20, 300, 4000) == 4321);
  CHECK(tcc_calls_unit() == 0);
  return 0;
}
