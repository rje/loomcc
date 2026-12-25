/* <stdio.h>: text to a string, or, a character at a time, to putchar: that of
   console.c, or one that the program defines. No floating point. */
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>

struct __loomcc_file { char unused; };
static struct __loomcc_file screen;
FILE *stdout = &screen, *stderr = &screen;

static void put_text(const char *text, unsigned length) {
  for (; length; length--)
    putchar((uint8_t)*text++);
}
#define PUT_TEXT put_text
#include "format.h"

int vsnprintf(char *restrict s, size_t n, const char *restrict f, va_list args) {
  char none;
  return format(n ? s : &none, n ? n - 1 : 0, f, args);
}

int vsprintf(char *restrict s, const char *restrict f, va_list args) { return vsnprintf(s, 0xffff, f, args); }

int snprintf(char *restrict s, size_t n, const char *restrict f, ...) {
  va_list args;
  int count;
  va_start(args, f);
  count = vsnprintf(s, n, f, args);
  va_end(args);
  return count;
}

int sprintf(char *restrict s, const char *restrict f, ...) {
  va_list args;
  int count;
  va_start(args, f);
  count = vsnprintf(s, 0xffff, f, args);
  va_end(args);
  return count;
}

int vprintf(const char *restrict f, va_list args) {
  return format(0, 0, f, args);
}

int printf(const char *restrict f, ...) {
  va_list args;
  int count;
  va_start(args, f);
  count = vprintf(f, args);
  va_end(args);
  return count;
}

int fprintf(FILE *restrict file, const char *restrict f, ...) {
  va_list args;
  int count;
  (void)file;
  va_start(args, f);
  count = vprintf(f, args);
  va_end(args);
  return count;
}

int puts(const char *s) {
  while (*s)
    putchar((uint8_t)*s++);
  putchar('\n');
  return 0;
}
