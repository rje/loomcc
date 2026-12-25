/* loomcc's own library (--standalone): each check that fails sets a bit of
   `wrong`; `done` is 0x600d at the end. Run by crates/driver/tests/standalone.rs. */
#include <limits.h>
#include <snesio.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

uint16_t done, zeroed[40];
uint32_t wrong;
uint16_t table[5] = {500, 400, 300, 200, 100};
const char *names[3] = {"pear", "apple", "fig"};
static uint8_t number;

static void check(int ok) {
  if (!ok)
    wrong |= 1ul << number;
  number++;
}

static char out[80];
static size_t printed;
int putchar(int c) {
  if (printed < sizeof out - 1)
    out[printed++] = (char)c;
  return c;
}

static int text(const char *want, const char *f, ...) {
  static char s[80];
  va_list args;
  int n;
  va_start(args, f);
  n = vsnprintf(s, sizeof s, f, args);
  va_end(args);
  return n == (int)strlen(want) && !strcmp(s, want);
}

static int by_value(const void *a, const void *b) {
  uint16_t x = *(const uint16_t *)a, y = *(const uint16_t *)b;
  return x < y ? -1 : x > y;
}
static int by_name(const void *a, const void *b) { return strcmp(*(const char *const *)a, *(const char *const *)b); }

static volatile uint16_t blanks;
static uint16_t counts[4];
static void blank(void) {
  uint8_t i;
  blanks++;
  for (i = 0; i < 4; i++)
    counts[i] += i;
}

static int sorted(void) {
  static int16_t list[50];
  static uint8_t seen[50];
  uint8_t i;
  for (i = 0; i < 50; i++)
    list[i] = (int16_t)((i * 37u) % 50);
  qsort(list, 50, 2, by_value);
  for (i = 0; i < 50; i++)
    if (list[i] != i)
      return 0;
  qsort(list, 0, 2, by_value);
  qsort(list, 1, 2, by_value);
  (void)seen;
  return 1;
}

static int allocates(void) {
  uint8_t *p[12];
  uint8_t round, i;
  uint16_t k;
  void *all;
  for (round = 0; round < 3; round++) {
    for (i = 0; i < 12; i++) {
      p[i] = malloc(100u * i + 1);
      if (!p[i])
        return 0;
      memset(p[i], i + 1, 100u * i + 1);
    }
    for (i = 0; i < 12; i++)
      for (k = 0; k < 100u * i + 1; k++)
        if (p[i][k] != i + 1)
          return 0;
    for (i = 0; i < 12; i++)
      free(p[(uint8_t)(i * 5u + round) % 12]);
  }
  /* All of it is one piece again. */
  all = malloc(64000u);
  if (!all || malloc(5000))
    return 0;
  free(all);
  all = calloc(200, 300);
  if (!all || ((uint8_t *)all)[59999u])
    return 0;
  free(all);
  if (calloc(300, 300))
    return 0;
  all = strcpy(malloc(4), "abc");
  all = realloc(all, 3000);
  if (!all || strcmp(all, "abc"))
    return 0;
  free(all);
  free(0);
  return 1;
}

int main(void) {
  static char s[40];
  static const uint16_t colors[2] = {SNES_RGB(0, 0, 31), SNES_RGB(31, 31, 31)};
  char *end;
  uint8_t i;

  for (i = 0; i < 40 && !zeroed[i]; i++) ;
  check(i == 40);
  check(table[0] == 500 && table[4] == 100 && !strcmp(names[1], "apple")); /* 1 */
  table[0]++;
  check(table[0] == 501);

  check(strlen("") == 0 && strlen("four") == 4);
  check(strcmp("a", "a") == 0 && strcmp("a", "b") < 0 && strcmp("ab", "a") > 0 && strcmp("\xff", "a") > 0);
  check(strncmp("abc", "abd", 2) == 0 && strncmp("abc", "abd", 3) < 0 && strncmp("a", "a", 9) == 0); /* 5 */
  check(!strcmp(strcat(strcpy(s, "one"), "two"), "onetwo") && !strcmp(strncat(s, "three", 2), "onetwoth"));
  strncpy(s, "ab", 5);
  check(s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 'o');
  strcpy(s, "hello");
  check(strchr(s, 'l') == s + 2 && strrchr(s, 'l') == s + 3 && !strchr(s, 'x') && strchr(s, 0) == s + 5);
  check(strstr(s, "llo") == s + 2 && !strstr(s, "lx") && strstr(s, "") == s);
  check(memcmp("a\0b", "a\0c", 3) < 0 && memcmp(s, s, 5) == 0 && memchr(s, 'o', 5) == s + 4 && !memchr(s, 'o', 4)); /* 10 */
  for (i = 0; i < 40; i++)
    s[i] = (char)i;
  memmove(s + 3, s, i - 9);
  check(s[2] == 2 && s[3] == 0 && s[33] == 30 && s[34] == 34);
  memmove(s, s + 3, i - 9);
  check(s[0] == 0 && s[30] == 30 && s[31] == 28);
  memcpy(s, "0123456789", i - 33);
  check(s[6] == '6' && s[7] == 7);

  check(atoi(" -123x") == -123 && atoi("") == 0 && abs(-5) == 5 && atol("70000") == 70000L);
  check(strtol("0x1fg", &end, 0) == 31 && *end == 'g' && strtol("077", 0, 0) == 63 && strtol("zz", 0, 36) == 1295); /* 15 */
  check(strtol("99999999999", 0, 10) == LONG_MAX && strtol("-2147483648", 0, 10) == LONG_MIN && strtol("0x", &end, 16) == 0 && *end == 'x');
  check(sorted());
  qsort(names, 3, sizeof names[0], by_name);
  check(!strcmp(names[0], "apple") && !strcmp(names[1], "fig") && !strcmp(names[2], "pear"));
  check(allocates());

  check(text("5 -5 65531 fffb", "%d %i %u %x", 5, -5, -5, -5)); /* 20 */
  check(text("[   42|42   |00042|+42| 42]", "[%5d|%-5d|%05d|%+d|% d]", 42, 42, 42, 42, 42));
  check(text("-0042 0x00ff 017 FFFF", "%05d %#06x %#o %X", -42, 255, 15, 0xffffu));
  check(text("-2147483648 4294967295 deadbeef", "%ld %lu %lx", LONG_MIN, 0xfffffffful, 0xdeadbeeful));
  check(text("abc|ab|  abc|abc  |%|x", "%s|%.2s|%5s|%-5s|%%|%c", "abc", "abc", "abc", "abc", 'x'));
  check(text("  007 [] -1 255", "%5.3d [%.0d] %hhd %hhu", 7, 0, 255, 255)); /* 25 */
  check(snprintf(s, 4, "%d", 12345) == 5 && !strcmp(s, "123") && snprintf(0, 0, "xy") == 2);
  printf("%s-%d", "ok", 7);
  puts("!");
  check(!strcmp(out, "ok-7!\n"));

  /* The screen, the frames and the joypads. */
  snes_on_vblank(blank);
  snes_wait();
  {
    uint16_t from = snes_frames, had = blanks;
    snes_to_cgram(0, colors, sizeof colors);
    INIDISP = 0x0f;
    for (i = 0; i < 10; i++)
      snes_wait();
    check((uint16_t)(snes_frames - from) == 10 && (uint16_t)(blanks - had) == 10 && counts[3] == 3 * counts[1]);
  }
  while (!(snes_pressed[0] & PAD_START))
    snes_wait();
  check(snes_pad[0] & PAD_START && !(snes_pad[0] & PAD_A));
  snes_wait();
  check(!snes_pressed[0] && snes_pad[0] & PAD_START); /* 30 */
  while (snes_pad[0])
    snes_wait();
  srand(7);
  check(rand() != rand());
  done = 0x600d;
  return 0;
}
