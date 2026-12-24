#include <stdarg.h>
int unit_sum(int n, ...);
int unit_vtext(char *out, const char *fmt, va_list ap);
int tcc_vsum(int n, va_list ap) {
  int s = 0;
  while (n--) s += va_arg(ap, int);
  return s;
}
static char text[40];
static int format(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  return unit_vtext(text, fmt, ap);
}
int tcc_calls_unit(void) {
  int k = 7;
  if (unit_sum(3, 100, k, -50) != 57) return 1;
  if (format("a%b#c%", "xy", 5, "z") != 7) return 2;
  if (text[0] != 'a' || text[1] != 'x' || text[4] != '5' || text[6] != 'z' || text[7]) return 3;
  return 0;
}
