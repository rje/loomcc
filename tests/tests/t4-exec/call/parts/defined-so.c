#include "loomcc-test.h"
u8 pool[8];
static int count;
void *pool_at(int n) { return pool + n; }
long times_70000(long n) { return n * 70000L; }
char low_byte(char c) { return c; }
int first_of_two(int a, int b) { return a; }
void count_up(void) { count++; }
int counted(void) { return count; }
// Too long to be inlined, and called again from itself.
int steps_down(u8 *p, long n) {
  if (n > 0) {
    p[2] = (u8)n;
    return steps_down(p, n - 1);
  }
  return p[2] == 1 && p == pool + 1;
}
