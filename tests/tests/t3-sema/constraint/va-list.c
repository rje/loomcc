// loomcc-do: compile
// loomcc-ref: clang
#include <stdarg.h>
int fixed(int n) {
  va_list ap;
  va_start(ap, n); // loomcc-error
  return n;
}
int list(int n, ...) {
  int ap;
  va_start(ap, n); // loomcc-error
  return va_arg(ap, int); // loomcc-error
}
