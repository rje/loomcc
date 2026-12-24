// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-nmi: everywhere
// loomcc-ref: tcc-rom
// The handler uses what the main program uses (shared helpers, calls through
// pointers, structures, multiplication and division, 32-bit arithmetic,
// block copies, variable arguments), and arrives before each instruction in
// turn. It must never change a result.
#include "loomcc-test.h"
#include <stdarg.h>
void nmiSet(void (*vblankRoutine)(void));
struct box { i16 x, y; u8 w, h; u16 tag[4]; };
static volatile u16 ticks;
static volatile u8 wrong;
static u16 table[4] = {10, 200, 3000, 40000};
static u16 mix(u16 a, u16 b) { u16 t = (u16)(a * 7u + b); u16 u = (u16)(t ^ (t >> 3)); return (u16)(u + a / (b | 1u)); }
static u16 twist(u16 a, u16 b) { u16 i, r = a; for (i = 0; i < (b & 3); i++) r = (u16)(r << (i + 1) | r >> 15); return r; }
static u32 wide(u32 a, u16 b) { return a * b + (a >> 3) + a / 1000u; }
static struct box grow(struct box b, u8 by) { b.w = (u8)(b.w + by); b.x = (i16)(b.x - by); b.tag[by & 3] = b.w; return b; }
static u16 sum(u8 n, ...) { va_list ap; u16 s = 0; va_start(ap, n); while (n--) s = (u16)(s * 3u + va_arg(ap, unsigned)); va_end(ap); return s; }
static u16 (*volatile op)(u16, u16) = mix;
static u16 pick(u8 k) {
  switch (k & 7) { case 0: return 5; case 1: return 50; case 2: return table[k & 3]; case 3: return 7; case 4: return mix(k, 9); default: return 1; }
}
static u16 work(u16 seed) {
  struct box b, *p = &b;
  u16 r = seed, i;
  b.x = 10; b.y = (i16)seed; b.w = 4; b.h = (u8)seed;
  for (i = 0; i < 4; i++) p->tag[i] = (u16)(table[i] + i);
  b = grow(b, (u8)(seed & 7));
  r = op(r, p->tag[seed & 3]);
  r ^= twist(b.w, seed);
  r = (u16)(r + (u16)wide(r, 300) + (u16)(wide(70000ul, seed) >> 16));
  r = (u16)(r + sum(3, r, seed, b.tag[1]) + pick((u8)seed) + (u16)(b.x % 7));
  return r;
}
static void on_vblank(void) { ticks++; if (work(2) != 52112u || work(5) != 46668u) wrong = 1; }
int main(void) {
  nmiSet(on_vblank);
  CHECK(work(2) == 52112u);
  CHECK(work(5) == 46668u);
  CHECK(!wrong);
  return 0;
}
