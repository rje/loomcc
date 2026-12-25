/* <string.h>. The compiler has its own code for memcpy and memset where it
   knows the size; these are for the rest. */
#include <string.h>
#include <stdint.h>

void *memcpy(void *restrict d, const void *restrict s, size_t n) {
  uint8_t *to = d;
  const uint8_t *from = s;
  size_t i, whole = n & ~1u;
  for (i = 0; i != whole; i += 2)
    *(uint16_t *)(to + i) = *(const uint16_t *)(from + i);
  if (n & 1)
    to[i] = from[i];
  return d;
}

void *memmove(void *d, const void *s, size_t n) {
  uint8_t *to = d;
  const uint8_t *from = s;
  /* (In one bank or in two, the lower one can be copied upwards.) */
  if ((uint32_t)to <= (uint32_t)from) {
    size_t i;
    for (i = 0; i != n; i++)
      to[i] = from[i];
  } else {
    while (n--)
      to[n] = from[n];
  }
  return d;
}

void *memset(void *d, int c, size_t n) {
  uint8_t *to = d;
  size_t i, whole = n & ~1u;
  uint16_t two = (uint8_t)c * 0x101u;
  for (i = 0; i != whole; i += 2)
    *(uint16_t *)(to + i) = two;
  if (n & 1)
    to[i] = (uint8_t)c;
  return d;
}

int memcmp(const void *a, const void *b, size_t n) {
  const uint8_t *p = a, *q = b;
  size_t i;
  for (i = 0; i != n; i++)
    if (p[i] != q[i])
      return p[i] - q[i];
  return 0;
}

void *memchr(const void *s, int c, size_t n) {
  const uint8_t *p = s;
  size_t i;
  for (i = 0; i != n; i++)
    if (p[i] == (uint8_t)c)
      return (void *)(p + i);
  return 0;
}

size_t strlen(const char *s) {
  size_t n = 0;
  while (s[n])
    n++;
  return n;
}

int strcmp(const char *a, const char *b) {
  size_t i = 0;
  while (a[i] && a[i] == b[i])
    i++;
  return (uint8_t)a[i] - (uint8_t)b[i];
}

int strncmp(const char *a, const char *b, size_t n) {
  size_t i;
  for (i = 0; i != n; i++) {
    if (a[i] != b[i])
      return (uint8_t)a[i] - (uint8_t)b[i];
    if (!a[i])
      break;
  }
  return 0;
}

char *strcpy(char *restrict d, const char *restrict s) {
  size_t i = 0;
  while ((d[i] = s[i]) != 0)
    i++;
  return d;
}

char *strncpy(char *restrict d, const char *restrict s, size_t n) {
  size_t i;
  for (i = 0; i != n && s[i]; i++)
    d[i] = s[i];
  for (; i != n; i++)
    d[i] = 0;
  return d;
}

char *strcat(char *restrict d, const char *restrict s) {
  strcpy(d + strlen(d), s);
  return d;
}

char *strncat(char *restrict d, const char *restrict s, size_t n) {
  char *end = d + strlen(d);
  size_t i;
  for (i = 0; i != n && s[i]; i++)
    end[i] = s[i];
  end[i] = 0;
  return d;
}

char *strchr(const char *s, int c) {
  for (;; s++) {
    if (*s == (char)c)
      return (char *)s;
    if (!*s)
      return 0;
  }
}

char *strrchr(const char *s, int c) {
  const char *last = 0;
  for (;; s++) {
    if (*s == (char)c)
      last = s;
    if (!*s)
      return (char *)last;
  }
}

char *strstr(const char *s, const char *what) {
  size_t n = strlen(what);
  for (;; s++) {
    if (!strncmp(s, what, n))
      return (char *)s;
    if (!*s)
      return 0;
  }
}
