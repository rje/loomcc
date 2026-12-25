/* The functions of <snesio.h> that are not in start.asm. */
#include <snesio.h>

volatile uint16_t snes_frames;
volatile uint16_t snes_pad[2];
uint16_t snes_pressed[2];
/* Those of the next snes_wait(). */
volatile uint16_t snes_pressed_next[2];

static void dma(uint8_t how, uint8_t port, const void *from, uint16_t bytes) {
  DMAP(0) = how;
  BBAD(0) = port;
  A1T(0) = (uint16_t)(uint32_t)from;
  A1B(0) = (uint8_t)((uint32_t)from >> 16);
  DAS(0) = bytes;
  MDMAEN = 1;
}

void snes_to_vram(uint16_t word_address, const void *from, uint16_t bytes) {
  VMAIN = 0x80;
  VMADD = word_address;
  dma(1, 0x18, from, bytes);
}

void snes_to_cgram(uint8_t color, const void *from, uint16_t bytes) {
  CGADD = color;
  dma(0, 0x22, from, bytes);
}

void snes_to_oam(const void *from) {
  OAMADD = 0;
  dma(0, 0x04, from, 544);
}

void snes_fill_vram(uint16_t word_address, uint16_t value, uint16_t words) {
  VMAIN = 0x80;
  VMADD = word_address;
  while (words--)
    VMDATA = value;
}
