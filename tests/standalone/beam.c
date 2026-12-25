/* Run by crates/driver/tests/standalone.rs: where the beam is when the function
   of snes_on_line starts, and when it has written five bytes. */
#include <snesio.h>

uint16_t calls, line, first = 999, last, done;
static volatile uint16_t nine = 9, sink;

static uint16_t dot(void) {
  uint16_t x = OPHCT;
  x |= (OPHCT & 1) << 8;
  line = OPVCT;
  line |= (OPVCT & 1) << 8;
  (void)STAT78;
  return x;
}
static void starts(void) {
  (void)SLHV;
  uint16_t x = dot();
  if (x < first) first = x;
  if (x > last) last = x;
  calls++;
}
static void writes(void) {
  uint16_t x;
  CGADD = 0;
  CGDATA = 3;
  CGDATA = 1;
  BG1HOFS = 5;
  BG1HOFS = 0;
  (void)SLHV;
  x = dot();
  /* On the next line already? */
  if (x < 100) x += 340;
  if (x > done) done = x;
  calls++;
}

int main(void) {
  uint16_t k;
  INIDISP = 15;
  snes_on_line(100, starts);
  for (k = 0; k < 6000; k++) {
    if (k == 3000) snes_on_line(100, writes);
    sink = sink * nine / 7 + (uint32_t)sink * nine % 1000;
  }
  calls |= 0x8000;
  for (;;) ;
}
