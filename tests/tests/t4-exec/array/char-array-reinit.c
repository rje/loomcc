// loomcc-do: run
// loomcc-int: agnostic
// loomcc-note: F47
// An array initialised from a string gets the string's terminating zero and
// zeros up to its end, each time its declaration is reached.
#include "loomcc-test.h"
static void fill(char *p, int n) { while (n--) *p++ = 'x'; }
static int len(const char *p) { int n = 0; while (*p++) n++; return n; }
int main(void) {
  int i, k;
  for (i = 0; i < 3; i++) {
    char exact[] = "loomcc";
    char longer[12] = "loomcc";
    char none[3] = "abc";
    char empty[5] = "";
    struct { char name[8]; int after; } s = { "ab", 7 };
    CHECK(len(exact) == 6 && len(longer) == 6 && len(empty) == 0 && len(s.name) == 2);
    for (k = 6; k < 12; k++) CHECK(longer[k] == 0);
    for (k = 0; k < 5; k++) CHECK(empty[k] == 0);
    for (k = 2; k < 8; k++) CHECK(s.name[k] == 0);
    CHECK(none[2] == 'c' && s.after == 7);
    fill(exact, sizeof exact);
    fill(longer, sizeof longer);
    fill(none, sizeof none);
    fill(empty, sizeof empty);
    fill(s.name, sizeof s.name);
  }
  return 0;
}
