// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16 tcc-rom
// Loops along a row that look at neighbours: one pointer reaches them all.
#include "loomcc-test.h"
typedef unsigned char u8;
typedef unsigned short u16;
typedef struct { u8 kind, life; u16 at; } cell;
u8 grid[6][16];
u16 words[5][9];
cell cells[4][5];
u16 pairs, sum;
void same_as_next(void) {
  u8 x, y;
  for (y = 0; y < 6; y++)
    for (x = 0; x < 15; x++) {
      u8 k = grid[y][x];
      if (k && k == grid[y][x + 1]) pairs++;
    }
}
void between(u8 from, u8 to) {
  u8 x, y;
  for (y = 0; y < 6; y++)
    for (x = from; x < to; x++)
      if (grid[y][x - 1] == grid[y][x + 1]) grid[y][x] ^= 0x80;
}
void words_down(u16 *row) {
  int i;
  for (i = 7; i > 0; i--) row[i] = row[i - 1] + row[i + 1];
}
void many_steps(u8 y) {
  u8 x;
  for (x = 0; x < 12; x += 3) grid[y][x + 2] = grid[y][x] + grid[y][x + 3];
}
u16 fields(u8 y) {
  u16 s = 0;
  u8 x;
  for (x = 0; x < 4; x++) s += cells[y][x].at - cells[y][x + 1].kind + cells[y][x + 1].life;
  return s;
}
u8 stops_early(u8 y, u8 what) {
  u8 x = 0;
  while (x < 15 && grid[y][x] != what && grid[y][x + 1] != what) x++;
  return x;
}
void two_rows(u8 a, u8 b) {
  u8 x;
  for (x = 0; x < 15; x++) grid[a][x] = grid[b][x + 1] - grid[a][x + 1];
}
int main(void) {
  u8 x, y;
  u16 h = 0;
  for (y = 0; y < 6; y++)
    for (x = 0; x < 16; x++) grid[y][x] = (x * 5 + y * 3) % 4 ? x / 3 + y : 0;
  for (y = 0; y < 5; y++)
    for (x = 0; x < 9; x++) words[y][x] = y * 100 + x;
  for (y = 0; y < 4; y++)
    for (x = 0; x < 5; x++) cells[y][x].kind = x + y, cells[y][x].life = 9 * x, cells[y][x].at = 1000 * y + x;
  same_as_next();
  h = h * 31 + pairs;
  between(1, 15);
  between(3, 3);
  words_down(words[2]);
  many_steps(4);
  h = h * 31 + fields(0) + fields(3);
  for (y = 0; y < 6; y++) h = h * 31 + stops_early(y, 2 * y + 1);
  two_rows(1, 5);
  for (y = 0; y < 6; y++)
    for (x = 0; x < 16; x++) h = h * 31 + grid[y][x];
  for (x = 0; x < 45; x++) h = h * 31 + words[x / 9][x % 9];
  CHECK(h == 32958);
  return 0;
}
