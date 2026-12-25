// loomcc-do: run
// loomcc-int: agnostic
// The code generator noted which value X holds and kept the note when X got
// another (F56): the byte itself where its double was, or the other way round.
#include "loomcc-test.h"

struct {
  u8 set[12];
  u8 on[12];
  u16 frame[12];
  u16 size[12];
} state;
u16 seen[12];
u8 a[256];

/* state.frame[i] twice, after state.set[i]: 2 * i must not become 4 * i. */
static void advance(u8 count)
{
  u8 i;
  for (i = 0; i < count; i++) {
    u16 f, last;
    if (!state.on[i]) continue;
    last = state.set[i];
    state.frame[i]++;
    f = state.frame[i];
    if (f > state.size[last]) { f = 0; state.frame[i] = 0; }
    seen[i] = f + last;
  }
}

/* `i` in X for the store, then `k`, then `i` compared again. */
static u16 back(u8 k)
{
  u8 i = 255, j = 200, r = 0;
  u16 left = 300;
  while (k++) {
    if (!--left) return 1;
    a[i] = i;
    for (; i == 200; i--) {
      if (!--left) return 2;
      if (j != 1) { r = r + a[k]; continue; }
      a[i]++;
    }
  }
  return left + r;
}

int main(void)
{
  u8 i;
  for (i = 0; i < 12; i++) {
    state.set[i] = 11 - i;
    state.on[i] = i != 4;
    state.frame[i] = i * 3;
    state.size[i] = 20;
  }
  advance(12);
  for (i = 0; i < 12; i++) {
    u16 f = i * 3 + 1;
    if (f > 20) f = 0;
    if (i == 4) { CHECK(state.frame[i] == 12); CHECK(seen[i] == 0); continue; }
    CHECK(state.frame[i] == f);
    CHECK(seen[i] == f + 11 - i);
  }
  CHECK(back(5) == 300 - 251);
  CHECK(a[255] == 255 && a[200] == 0);
  return 0;
}
