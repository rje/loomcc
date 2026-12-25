// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// Signed comparisons of numbers that are known to be small, and of some that
// only look so: at the edges of what they can be.
#include "loomcc-test.h"
typedef signed char s8;
typedef unsigned char u8;
typedef short s16;
typedef unsigned short u16;

const s8 bytes[7] = {-128, -127, -1, 0, 1, 126, 127};
const s16 words[9] = {-32768, -32767, -16385, -16384, -1, 0, 16383, 16384, 32767};
u16 sum;
static void mix(u8 bit) { sum = (u16)((sum << 1 | sum >> 15) ^ bit); }

void constants(s8 x) {
  s16 v = x;
  if (v < -129) mix(1); else mix(0);
  if (v <= -129) mix(1); else mix(0);
  if (v > -129) mix(1); else mix(0);
  if (v >= -129) mix(1); else mix(0);
  if (v < -128) mix(1); else mix(0);
  if (v <= -128) mix(1); else mix(0);
  if (v > -128) mix(1); else mix(0);
  if (v >= -128) mix(1); else mix(0);
  if (v < -127) mix(1); else mix(0);
  if (v <= -127) mix(1); else mix(0);
  if (v > -127) mix(1); else mix(0);
  if (v >= -127) mix(1); else mix(0);
  if (v < -1) mix(1); else mix(0);
  if (v <= -1) mix(1); else mix(0);
  if (v > -1) mix(1); else mix(0);
  if (v >= -1) mix(1); else mix(0);
  if (v < 0) mix(1); else mix(0);
  if (v <= 0) mix(1); else mix(0);
  if (v > 0) mix(1); else mix(0);
  if (v >= 0) mix(1); else mix(0);
  if (v < 1) mix(1); else mix(0);
  if (v <= 1) mix(1); else mix(0);
  if (v > 1) mix(1); else mix(0);
  if (v >= 1) mix(1); else mix(0);
  if (v < 13) mix(1); else mix(0);
  if (v <= 13) mix(1); else mix(0);
  if (v > 13) mix(1); else mix(0);
  if (v >= 13) mix(1); else mix(0);
  if (v < 126) mix(1); else mix(0);
  if (v <= 126) mix(1); else mix(0);
  if (v > 126) mix(1); else mix(0);
  if (v >= 126) mix(1); else mix(0);
  if (v < 127) mix(1); else mix(0);
  if (v <= 127) mix(1); else mix(0);
  if (v > 127) mix(1); else mix(0);
  if (v >= 127) mix(1); else mix(0);
  if (v < 128) mix(1); else mix(0);
  if (v <= 128) mix(1); else mix(0);
  if (v > 128) mix(1); else mix(0);
  if (v >= 128) mix(1); else mix(0);
  if (v < 255) mix(1); else mix(0);
  if (v <= 255) mix(1); else mix(0);
  if (v > 255) mix(1); else mix(0);
  if (v >= 255) mix(1); else mix(0);
  if (v < 256) mix(1); else mix(0);
  if (v <= 256) mix(1); else mix(0);
  if (v > 256) mix(1); else mix(0);
  if (v >= 256) mix(1); else mix(0);
}
void differences(u8 a, u8 b) {
  s16 d = (s16)a - (s16)b;
  if (d < -256) mix(1); else mix(0);
  if (d <= -256) mix(1); else mix(0);
  if (d > -256) mix(1); else mix(0);
  if (d >= -256) mix(1); else mix(0);
  if (d < -255) mix(1); else mix(0);
  if (d <= -255) mix(1); else mix(0);
  if (d > -255) mix(1); else mix(0);
  if (d >= -255) mix(1); else mix(0);
  if (d < -3) mix(1); else mix(0);
  if (d <= -3) mix(1); else mix(0);
  if (d > -3) mix(1); else mix(0);
  if (d >= -3) mix(1); else mix(0);
  if (d < 0) mix(1); else mix(0);
  if (d <= 0) mix(1); else mix(0);
  if (d > 0) mix(1); else mix(0);
  if (d >= 0) mix(1); else mix(0);
  if (d < 4) mix(1); else mix(0);
  if (d <= 4) mix(1); else mix(0);
  if (d > 4) mix(1); else mix(0);
  if (d >= 4) mix(1); else mix(0);
  if (d < 255) mix(1); else mix(0);
  if (d <= 255) mix(1); else mix(0);
  if (d > 255) mix(1); else mix(0);
  if (d >= 255) mix(1); else mix(0);
}
void pairs(s8 a, u8 b) {
  s16 x = a, y = b;
  if (x < y) mix(1); else mix(0);
  if (y < x * 2) mix(1); else mix(0);
  if (x + y < x - y) mix(1); else mix(0);
  mix((u8)(x * 3 < y));
  if (x <= y) mix(1); else mix(0);
  if (y <= x * 2) mix(1); else mix(0);
  if (x + y <= x - y) mix(1); else mix(0);
  mix((u8)(x * 3 <= y));
  if (x > y) mix(1); else mix(0);
  if (y > x * 2) mix(1); else mix(0);
  if (x + y > x - y) mix(1); else mix(0);
  mix((u8)(x * 3 > y));
  if (x >= y) mix(1); else mix(0);
  if (y >= x * 2) mix(1); else mix(0);
  if (x + y >= x - y) mix(1); else mix(0);
  mix((u8)(x * 3 >= y));
}
// Quarters fit; halves and whole words may be too far apart.
void far(s16 a, s16 b) {
  if ((a >> 2) < (b >> 2)) mix(1); else mix(0);
  if ((a >> 2) <= (b >> 2)) mix(1); else mix(0);
  if ((a >> 2) > (b >> 2)) mix(1); else mix(0);
  if ((a >> 2) >= (b >> 2)) mix(1); else mix(0);
  if ((a >> 1) < (b >> 1)) mix(1); else mix(0);
  if ((a >> 1) <= (b >> 1)) mix(1); else mix(0);
  if ((a >> 1) > (b >> 1)) mix(1); else mix(0);
  if ((a >> 1) >= (b >> 1)) mix(1); else mix(0);
  if (a < b) mix(1); else mix(0);
  if (a <= b) mix(1); else mix(0);
  if (a > b) mix(1); else mix(0);
  if (a >= b) mix(1); else mix(0);
  if ((a >> 1) < (b >> 2)) mix(1); else mix(0);
  if ((a >> 1) <= (b >> 2)) mix(1); else mix(0);
  if ((a >> 1) > (b >> 2)) mix(1); else mix(0);
  if ((a >> 1) >= (b >> 2)) mix(1); else mix(0);
  if ((s8)a < (b >> 1)) mix(1); else mix(0);
  if ((s8)a <= (b >> 1)) mix(1); else mix(0);
  if ((s8)a > (b >> 1)) mix(1); else mix(0);
  if ((s8)a >= (b >> 1)) mix(1); else mix(0);
  if ((a & 0x3fff) < (b >> 1)) mix(1); else mix(0);
  if ((a & 0x3fff) <= (b >> 1)) mix(1); else mix(0);
  if ((a & 0x3fff) > (b >> 1)) mix(1); else mix(0);
  if ((a & 0x3fff) >= (b >> 1)) mix(1); else mix(0);
  if ((a & 0x7fff) < (b >> 2)) mix(1); else mix(0);
  if ((a & 0x7fff) <= (b >> 2)) mix(1); else mix(0);
  if ((a & 0x7fff) > (b >> 2)) mix(1); else mix(0);
  if ((a & 0x7fff) >= (b >> 2)) mix(1); else mix(0);
  if ((a >> 1) < -32768) mix(1); else mix(0);
  if ((a >> 1) <= -32768) mix(1); else mix(0);
  if ((a >> 1) > -32768) mix(1); else mix(0);
  if ((a >> 1) >= -32768) mix(1); else mix(0);
  if ((a >> 1) < -16384) mix(1); else mix(0);
  if ((a >> 1) <= -16384) mix(1); else mix(0);
  if ((a >> 1) > -16384) mix(1); else mix(0);
  if ((a >> 1) >= -16384) mix(1); else mix(0);
  if ((a >> 1) < 16383) mix(1); else mix(0);
  if ((a >> 1) <= 16383) mix(1); else mix(0);
  if ((a >> 1) > 16383) mix(1); else mix(0);
  if ((a >> 1) >= 16383) mix(1); else mix(0);
  if ((a >> 1) < 32767) mix(1); else mix(0);
  if ((a >> 1) <= 32767) mix(1); else mix(0);
  if ((a >> 1) > 32767) mix(1); else mix(0);
  if ((a >> 1) >= 32767) mix(1); else mix(0);
}

int main(void) {
  u8 i, j;
  sum = 1;
  for (i = 0; i < 7; i++) constants(bytes[i]);
  CHECK(sum == 52386u);
  for (i = 0; i < 7; i++) for (j = 0; j < 7; j++) differences((u8)bytes[i], (u8)bytes[j]);
  CHECK(sum == 63283u);
  for (i = 0; i < 7; i++) for (j = 0; j < 7; j++) pairs(bytes[i], (u8)bytes[j]);
  CHECK(sum == 30772u);
  for (i = 0; i < 9; i++) for (j = 0; j < 9; j++) far(words[i], words[j]);
  CHECK(sum == 56799u);
  return 0;
}
