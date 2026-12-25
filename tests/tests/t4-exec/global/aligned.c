// Variables on boundaries that the program asks for; labels in front of
// declarations and ends of blocks.
// loomcc-do: run
// loomcc-int: 16
#include <stddef.h>
#include "loomcc-test.h"

static u8 before;
__attribute__((aligned(256))) static u8 page[16];
static u8 between = 3;
u16 lines[5] __attribute__((aligned(16)));
_Alignas(4) static u8 four;
_Alignas(512) static const u8 table[] = {1, 2, 3};
static const u8 odd[] = {7};
const u16 words[] __attribute__((aligned(128))) = {500, 600};

#define AT(x) ((u16)(u32)&(x))

__attribute__((noinline)) static u16 pick(u8 k) {
  switch (k) {
  case 0:
    u16 a = 5;
    return a + k;
  case 1:
  default:
    u16 b = 7;
    if (k > 200) goto out;
    return b + k;
  }
out:
  static _Alignas(64) u8 own[3];
  own[1]++;
  return own[1] + (AT(own) & 63);
}

int main(void) {
  nullptr_t none = nullptr;
  CHECK(!(AT(page) & 255) && !(AT(lines) & 15) && !(AT(four) & 3));
  CHECK(!(AT(table) & 511) && !(AT(words) & 127));
  CHECK(!before && !page[15] && !lines[4] && !four);
  before = 1, page[0] = 2, page[15] = 3, lines[0] = 4, lines[4] = 5, four = 6;
  CHECK(before == 1 && page[0] == 2 && page[15] == 3 && lines[0] == 4 && lines[4] == 5 && four == 6 && between == 3);
  CHECK(table[2] == 3 && odd[0] == 7 && words[1] == 600);
  CHECK(pick(0) == 5 && pick(1) == 8 && pick(201) == 1 && pick(202) == 2 && none == NULL);
  return 0;
}
