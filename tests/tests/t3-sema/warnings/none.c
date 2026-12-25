// loomcc-do: compile
// loomcc-int: 16
// loomcc-ref:
// loomcc-options: -Werror
// And valid C that looks a little like it.
typedef unsigned char u8;
typedef unsigned short u16;
typedef short s16;
#define INSIDE(n, size) ((n) >= 0 && (n) < (size))
struct open { u8 n; u8 data[1]; } *op;
u8 table[4];
int set;
int all(int x, u8 b, u16 u, s16 s) {
  u8 *end = &table[4], *p;
  int later;
  if (INSIDE(u, 9)) b++;
  if (sizeof(int) > 4) b++;
  if ((x = set)) b++;
  if (b == 255 || b >= 1 || (b & 7) == 7 || s == -1 || b - 1 < 0) b++;
  for (p = table; p < end; p++) *p = 0;
  op->data[3] = 1;
  b >>= 7;
  (void)(x == 1);
  if (x) later = 1;
  if (x) b += later;
  switch (x) {
  case 1: return 1;
  default: return b;
  }
}
int forever(void) { for (;;) if (set) return 1; }
int stops(int x) { do { if (x++ == 9) return x; } while (1); }
int from_assembly(void) { asm("lda.w set\n sta.b tcc__r0"); }
int main(void) { set = all(1, 2, 3, 4) + forever() + stops(1) + from_assembly(); }
