/* <stdio.h>: text to a string, or, a character at a time, to putchar, which a
   program defines to put it on its screen. No floating point. */
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>

struct __loomcc_file { char unused; };
static struct __loomcc_file screen;
FILE *stdout = &screen, *stderr = &screen;

/* Where it goes; no `at` is putchar. */
typedef struct { char *at; size_t room; int count; } sink;

static void put(sink *to, char c) {
  to->count++;
  if (!to->at) {
    putchar((uint8_t)c);
  } else if (to->room > 1) {
    to->room--;
    *to->at++ = c;
  }
}

static void fill(sink *to, char c, int n) {
  for (; n > 0; n--)
    put(to, c);
}

enum { LEFT = 1, ZEROS = 2, PLUS = 4, SPACE = 8, OTHER = 16, UPPER = 32 };

static void format(sink *to, const char *f, va_list args) {
  char c;
  while ((c = *f++) != 0) {
    char digits[12], sign = 0;
    const char *text = digits;
    uint8_t flags = 0, base = 10, wide = 0, is_signed = 0;
    int width = 0, precision = -1, length = 0, zeros = 0, prefix = 0;
    unsigned long n;
    if (c != '%') {
      put(to, c);
      continue;
    }
    for (;; f++) {
      if (*f == '-') flags |= LEFT;
      else if (*f == '0') flags |= ZEROS;
      else if (*f == '+') flags |= PLUS;
      else if (*f == ' ') flags |= SPACE;
      else if (*f == '#') flags |= OTHER;
      else break;
    }
    if (*f == '*') {
      f++;
      width = va_arg(args, int);
      if (width < 0)
        flags |= LEFT, width = -width;
    } else {
      while (*f >= '0' && *f <= '9')
        width = width * 10 + (*f++ - '0');
    }
    if (*f == '.') {
      precision = 0;
      if (*++f == '*') {
        f++;
        precision = va_arg(args, int);
      } else {
        while (*f >= '0' && *f <= '9')
          precision = precision * 10 + (*f++ - '0');
      }
    }
    /* int is 16 bits, long and long long are 32. */
    for (;; f++) {
      if (*f == 'l' || *f == 'j') wide = 1;
      else if (*f == 'h') wide = wide == 2 ? 3 : 2;
      else if (*f != 'z' && *f != 't') break;
    }
    c = *f;
    if (!c)
      break;
    f++;
    switch (c) {
    case 'c':
      digits[0] = (char)va_arg(args, int);
      length = 1;
      break;
    case 's':
      text = va_arg(args, const char *);
      if (!text)
        text = "(null)";
      while (length != precision && text[length])
        length++;
      break;
    case 'd':
    case 'i': is_signed = 1; goto number;
    case 'o': base = 8; goto number;
    case 'X': flags |= UPPER; /* fall through */
    case 'x': base = 16; goto number;
    case 'p': base = 16, precision = 6, wide = 1; goto number;
    case 'u':
    number: {
      char *p = digits + sizeof digits;
      if (wide == 1)
        n = va_arg(args, unsigned long);
      else if (is_signed)
        n = (long)va_arg(args, int);
      else
        n = va_arg(args, unsigned);
      if (wide == 3)
        n = is_signed ? (unsigned long)(signed char)n : (uint8_t)n;
      if (is_signed) {
        if ((long)n < 0)
          sign = '-', n = -n;
        else if (flags & PLUS)
          sign = '+';
        else if (flags & SPACE)
          sign = ' ';
      }
      if (flags & OTHER && n && base == 16)
        prefix = 2;
      while (n) {
        uint8_t d = (uint8_t)(n % base);
        *--p = d < 10 ? '0' + d : (flags & UPPER ? 'A' : 'a') + d - 10;
        n /= base;
      }
      text = p;
      length = (int)(digits + sizeof digits - p);
      zeros = (precision < 0 ? 1 : precision) - length;
      if (flags & OTHER && base == 8 && zeros <= 0)
        zeros = 1;
      if (zeros < 0)
        zeros = 0;
      if (precision < 0 && (flags & (ZEROS | LEFT)) == ZEROS) {
        int all = width - length - prefix - (sign != 0);
        if (all > zeros)
          zeros = all;
      }
      break;
    }
    default: /* %% too */
      digits[0] = c;
      length = 1;
    }
    width -= length + zeros + prefix + (sign != 0);
    if (!(flags & LEFT))
      fill(to, ' ', width);
    if (sign)
      put(to, sign);
    if (prefix) {
      put(to, '0');
      put(to, flags & UPPER ? 'X' : 'x');
    }
    fill(to, '0', zeros);
    while (length--)
      put(to, *text++);
    if (flags & LEFT)
      fill(to, ' ', width);
  }
}

int vsnprintf(char *restrict s, size_t n, const char *restrict f, va_list args) {
  char none;
  sink to;
  to.at = n ? s : &none;
  to.room = n ? n : 1;
  to.count = 0;
  format(&to, f, args);
  *to.at = 0;
  return to.count;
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
  sink to;
  to.at = 0, to.room = 0, to.count = 0;
  format(&to, f, args);
  return to.count;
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

/* Nowhere, until the program has one of its own. */
int putchar(int c) { return c; }
