// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// Work of which only the lower byte is stored, next to other byte stores;
// some of it needs all 16 bits after all.
#include "loomcc-test.h"
u8 out[16], attr;
u16 word, wide, sum;
volatile u16 port;
u16 reads;

void entry(u16 at, u16 x, u16 y, u16 tile, u8 a) {
  u8 *o = &out[at << 2];
  o[0] = (u8)x;
  o[1] = (u8)y;
  o[2] = (u8)tile;
  o[3] = a | (tile >> 8 & 1);
}
void both(u16 x) { out[0] = (u8)x; wide = x + word; out[1] = (u8)wide; out[2] = wide >> 8; }
void sums(u16 x, u16 y) { out[3] = 1; out[4] = (u8)(x + y); out[5] = (u8)(x - y); out[6] = (x + y) >> 8; sum = x + y; }
void shifts(u16 x) { out[7] = 2; out[8] = (x & 0xf0) >> 4; out[9] = (x & 0x1f0) >> 4; out[10] = (u8)(x << 1 | 1); }
u16 after(u16 x) { u16 v = x ^ 0x5a5a; out[11] = (u8)v; return v; }
void outside(void) { out[12] = 0; out[13] = port >> 8; out[14] = attr ^ 0xff; }
u8 carries(u16 a, u16 b, u16 c) { u32 s = (u32)a + b; out[15] = (u8)s; return (u8)((s >> 16) + c); }

int main(void) {
  u16 i;
  word = 0x01ff;
  for (i = 0; i < 24; i++) {
    u16 x = i * 0x2f1b, y = i * 0x0b35 + 7;
    entry(i & 3, x, y, x ^ y, (u8)(i << 1));
    CHECK(out[(i & 3) * 4] == x % 256 && out[(i & 3) * 4 + 1] == y % 256 && out[(i & 3) * 4 + 2] == (x ^ y) % 256);
    CHECK(out[(i & 3) * 4 + 3] == i * 2 + (x ^ y) / 256 % 2);
    both(x);
    CHECK(wide == (u16)(x + 0x1ff) && out[0] == x % 256 && out[1] == wide % 256 && out[2] == wide / 256);
    sums(x, y);
    CHECK(sum == (u16)(x + y) && out[4] == sum % 256 && out[5] == (u16)(x - y) % 256 && out[6] == sum / 256);
    shifts(x);
    CHECK(out[8] == x / 16 % 16 && out[9] == x / 16 % 32 && out[10] == x % 128 * 2 + 1);
    CHECK(after(x) == (x ^ 0x5a5a) && out[11] == (x ^ 0x5a5a) % 256);
    port = x; attr = (u8)y;
    outside();
    CHECK(out[13] == x / 256 && out[14] == 255 - y % 256);
    CHECK(carries(x, y, 3) == 3 + ((u16)(x + y) < x) && out[15] == (u16)(x + y) % 256);
  }
  return 0;
}
