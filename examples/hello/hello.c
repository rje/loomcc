/* loomcc --standalone hello.c -o hello.sfc */
#include <snesio.h>
#include <stdio.h>

int main(void) {
  uint16_t presses = 0;
  snes_console();
  puts("Hello from C on the SNES!\n");
  puts("The quick brown fox jumps over\nthe lazy dog, 0123456789 times.");
  puts("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~");
  for (;;) {
    snes_wait();
    presses += (snes_pressed[0] & PAD_A) != 0;
    snes_at(0, 8);
    printf("frame %5u, pad %04x\nA pressed %u times", snes_frames, snes_pad[0], presses);
  }
}
