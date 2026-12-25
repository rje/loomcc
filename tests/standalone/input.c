/* A mouse, and five joypads: crates/driver/tests/standalone.rs plugs them in and
   looks at the variables. */
#include <snesio.h>

int16_t x = 100, y = -50;
uint8_t held, wanted_speed, which, there;
uint16_t rounds, pads[5];

int main(void) {
  for (;;) {
    snes_wait();
    if (which == 0) {
      if (wanted_speed)
        snes_mouse_speed(0, wanted_speed - 1), wanted_speed = 0;
      held = snes_mouse(0, &x, &y);
    } else if (which == 1)
      held = snes_mouse(1, &x, &y);
    else
      there = snes_five_pads(pads);
    rounds++;
  }
}
