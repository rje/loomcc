/* <stdlib.h>; exit and abort are in start.asm. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

int abs(int x) { return x < 0 ? -x : x; }
long labs(long x) { return x < 0 ? -x : x; }

long strtol(const char *restrict s, char **restrict end, int base) {
  const char *p = s, *digits;
  unsigned long n = 0, most;
  int negative = 0, over = 0;
  while (*p == ' ' || *p >= '\t' && *p <= '\r')
    p++;
  if (*p == '-' || *p == '+')
    negative = *p++ == '-';
  if ((base == 0 || base == 16) && *p == '0' && (p[1] | 0x20) == 'x' &&
      (p[2] >= '0' && p[2] <= '9' || (p[2] | 0x20) >= 'a' && (p[2] | 0x20) <= 'f'))
    p += 2, base = 16;
  if (base == 0)
    base = *p == '0' ? 8 : 10;
  most = negative ? 0x80000000ul : 0x7ffffffful;
  for (digits = p;; p++) {
    uint8_t c = *p, d;
    if (c >= '0' && c <= '9')
      d = c - '0';
    else if ((c | 0x20) >= 'a' && (c | 0x20) <= 'z')
      d = (c | 0x20) - 'a' + 10;
    else
      break;
    if (d >= base)
      break;
    if (n > (most - d) / base)
      over = 1;
    n = n * base + d;
  }
  if (end)
    *end = (char *)(p == digits ? s : p);
  if (over)
    n = most;
  return negative ? -n : n;
}

int atoi(const char *s) { return (int)strtol(s, 0, 10); }
long atol(const char *s) { return strtol(s, 0, 10); }

static uint16_t seed = 1;
void srand(unsigned n) { seed = n ? n : 1; }
/* All numbers but 0 in some order (Marsaglia's xorshift). */
int rand(void) {
  seed ^= seed << 7;
  seed ^= seed >> 9;
  seed ^= seed << 8;
  return seed & RAND_MAX;
}

/* A heap sort: no recursion, and no worst case. */
static void swap(uint8_t *a, uint8_t *b, size_t size) {
  size_t i;
  for (i = 0; i != size; i++) {
    uint8_t t = a[i];
    a[i] = b[i];
    b[i] = t;
  }
}

void qsort(void *list, size_t count, size_t size, int (*compare)(const void *, const void *)) {
  uint8_t *a = list;
  size_t start = count / 2 * size, end = count * size;
  if (count < 2 || size == 0)
    return;
  for (;;) {
    size_t at, child;
    if (start) {
      start -= size;
    } else {
      end -= size;
      if (!end)
        return;
      swap(a, a + end, size);
    }
    for (at = start; (child = 2 * at + size) < end && child > at; at = child) {
      if (child + size < end && compare(a + child, a + child + size) < 0)
        child += size;
      if (compare(a + at, a + child) >= 0)
        break;
      swap(a + at, a + child, size);
    }
  }
}

/* The heap is what the program's variables leave of bank $7F: blocks with their
   size (even, with this word) before them, and the free ones in a list by
   address, each with the offset of the next in the bank after its size. */
void *lcc_heap(void);
#define AT(at) ((uint16_t *)(0x7f0000ul + (at)))
static uint16_t first;
static uint8_t ready;

void *malloc(size_t n) {
  uint16_t at, before = 0, size;
  if (!ready) {
    uint16_t start = ((uint16_t)(uint32_t)lcc_heap() + 1) & ~1u;
    /* (0 is no block: the first word stays unused if there are no variables.) */
    if (start == 0)
      start = 2;
    ready = 1;
    if (start < 0xfffa) {
      first = start;
      AT(first)[0] = 0xfffe - start;
      AT(first)[1] = 0;
    }
  }
  if (n == 0 || n > 0xfff0)
    return 0;
  size = (n + 3) & ~1u;
  if (size < 4)
    size = 4;
  for (at = first; at; before = at, at = AT(at)[1]) {
    uint16_t has = AT(at)[0], next = AT(at)[1];
    if (has < size)
      continue;
    if (has - size >= 4) {
      uint16_t rest = at + size;
      AT(rest)[0] = has - size;
      AT(rest)[1] = next;
      AT(at)[0] = size;
      next = rest;
    }
    if (before)
      AT(before)[1] = next;
    else
      first = next;
    return AT(at + 2);
  }
  return 0;
}

void free(void *p) {
  uint16_t at = (uint16_t)(uint32_t)p - 2, before = 0, next;
  if (!p)
    return;
  for (next = first; next && next < at; next = AT(next)[1])
    before = next;
  if (next && at + AT(at)[0] == next) {
    AT(at)[0] += AT(next)[0];
    next = AT(next)[1];
  }
  AT(at)[1] = next;
  if (!before) {
    first = at;
  } else if (before + AT(before)[0] == at) {
    AT(before)[0] += AT(at)[0];
    AT(before)[1] = next;
  } else {
    AT(before)[1] = at;
  }
}

void *calloc(size_t n, size_t m) {
  uint32_t size = (uint32_t)n * m;
  void *p = size > 0xffff ? 0 : malloc((size_t)size);
  return p ? memset(p, 0, (size_t)size) : 0;
}

void *realloc(void *p, size_t n) {
  size_t had;
  void *q;
  if (!p)
    return malloc(n);
  had = ((uint16_t *)p)[-1] - 2;
  if (n && n <= had)
    return p;
  q = malloc(n);
  if (q)
    memcpy(q, p, had);
  if (q || !n)
    free(p);
  return q;
}
