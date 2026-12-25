/* Run by crates/driver/tests/standalone.rs: a function at lines of the screen,
   while the rest of the program works. */
#include <snesio.h>
#include <string.h>

uint16_t rounds, wrong, calls;
static uint16_t copy[64];
static volatile uint16_t nine = 9;

static void bottom(void);
static void middle(void);

static void color(uint16_t c) {
  CGADD = 0;
  CGDATA = c;
  CGDATA = c >> 8;
}
static void top(void) {
  color(SNES_RGB(31, 0, 0));
  calls++;
  snes_on_line(100, middle);
}
static void middle(void) {
  color(SNES_RGB(0, 31, 0));
  snes_on_line(180, bottom);
}
static void bottom(void) {
  color(SNES_RGB(0, 0, 31));
  snes_on_line(40, top);
}
static void blank(void) { color(0); }

int main(void) {
  uint16_t k;
  INIDISP = 15;
  snes_on_vblank(blank);
  snes_on_line(40, top);
  for (;;) {
    uint32_t product = 1;
    for (k = 0; k < 9; k++) product = product * nine + k;
    if (product != 393473933ul) wrong++;
    for (k = 0; k < 64; k++) copy[k] = k * nine / 3;
    for (k = 0; k < 64; k++)
      if (copy[k] != 3 * k) wrong++;
    if (!(rounds & 7)) snes_fill_vram(0x1000, rounds, 20);
    rounds++;
  }
}
