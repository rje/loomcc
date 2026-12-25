// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir
// loomcc-ref: tcc-rom
// loomcc-skip-mode: own
// Variables shared with an interrupt handler, not declared volatile. C lets a
// compiler read them once; no SNES game expects that (F58).
#include "loomcc-test.h"
extern u8 vblank_flag;
extern u16 snes_vblank_count;
void nmiSet(void (*handler)(void));
typedef volatile unsigned char vu8;
u8 ready;
u16 frames;
static u16 list[4];
struct { u16 pad; u8 done; } state;
static void beat(u16 *n) { ++*n; }
static void on_vblank(void) { ready = 1; beat(&frames); list[frames & 3] = frames; state.done = 1; }
static u16 wait_for(u16 n) { u16 turns = 0; while (frames < n) turns++; return turns; }
int main(void) {
  u16 last, k;
  nmiSet(on_vblank);
  *(vu8 *)0x4200 = 0x81;
  ready = 0;
  while (!ready) ;
  last = frames;
  while (frames == last) ;
  CHECK(frames != last);
  CHECK(wait_for(frames + 2) > 0);
  for (k = 0; k < 3; k++) {
    state.done = 0;
    while (!state.done) { }
  }
  last = frames;
  do { k = list[last & 3]; } while (k == list[(last + 1) & 3] || frames == last);
  last = snes_vblank_count;
  while (snes_vblank_count == last) ;
  CHECK(snes_vblank_count != last);
  *(vu8 *)0x4200 = 0;
  return 0;
}
