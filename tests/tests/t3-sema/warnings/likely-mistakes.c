// loomcc-do: compile
// loomcc-int: 16
// loomcc-ref:
// Valid C that hardly ever means what it says.
typedef unsigned char u8;
typedef signed char s8;
typedef unsigned short u16;
typedef short s16;
u8 table[4];
int set;
int all(int x, u8 b, u16 u, s16 s) {
  u8 k;
  if (b > 256) return 1; // loomcc-warning: always false
  if (b == -1) return 1; // loomcc-warning: always false
  if (u < 0) return 2; // loomcc-warning: always false
  if (s == 40000) return 2; // loomcc-warning: always false
  if ((b & 7) != 9) return 2; // loomcc-warning: always true
  if ((s8)b < 128) return 2; // loomcc-warning: always true
  for (k = 0; k < 256; k++) table[k & 3] = 0; // loomcc-warning: always true
  if (x = 3) return 3; // loomcc-warning: as a condition
  while (x = set) return 3; // loomcc-warning: as a condition
  table[4] = 1; // loomcc-warning: outside the array
  x = x << 16; // loomcc-warning: shift by 16
  x == 5; // loomcc-warning: not used
  return 0;
}
int nothing(int x) { if (x) return 1; } // loomcc-warning: without returning
int early(void) {
  int unset; // loomcc-warning: before it has a value
  set = unset;
  unset = 1;
  return unset;
}
