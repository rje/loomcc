/* The functions of <snesio.h> that are not in start.asm. */
#include <snesio.h>

volatile uint16_t snes_frames;
volatile uint16_t snes_pad[2];
uint16_t snes_pressed[2];
/* Those of the next snes_wait(). */
volatile uint16_t snes_pressed_next[2];

/* While it is not 0, an interrupt leaves video memory alone (start.asm): it
   would change the address in the middle of a copy. */
extern volatile uint16_t lcc_in_interrupt;

static void dma(uint8_t how, uint8_t port, const void *from, uint16_t bytes) {
  DMAP(0) = how;
  BBAD(0) = port;
  A1T(0) = (uint16_t)(uint32_t)from;
  A1B(0) = (uint8_t)((uint32_t)from >> 16);
  DAS(0) = bytes;
  MDMAEN = 1;
}

void snes_to_vram(uint16_t word_address, const void *from, uint16_t bytes) {
  lcc_in_interrupt++;
  VMAIN = 0x80;
  VMADD = word_address;
  dma(1, 0x18, from, bytes);
  lcc_in_interrupt--;
}

void snes_to_cgram(uint8_t color, const void *from, uint16_t bytes) {
  lcc_in_interrupt++;
  CGADD = color;
  dma(0, 0x22, from, bytes);
  lcc_in_interrupt--;
}

void snes_to_oam(const void *from) {
  lcc_in_interrupt++;
  OAMADD = 0;
  dma(0, 0x04, from, 544);
  lcc_in_interrupt--;
}

extern void (*volatile lcc_line_handler)(void);

/* The dot of the line above at which start.asm has to begin for the handler to
   start when the beam has left the picture, at dot 274 (tests/standalone/beam.c
   measures it). */
#ifdef __LOOMCC_SLOWROM__
#define DOT 26
#else
#define DOT 60
#endif

void snes_on_line(uint8_t line, void (*handler)(void)) {
  NMITIMEN = 0x81; /* not while the address is half-written */
  lcc_line_handler = handler;
  HTIME = DOT;
  VTIME = line;
  if (handler)
    NMITIMEN = 0xb1;
}

void snes_fill_vram(uint16_t word_address, uint16_t value, uint16_t words) {
  lcc_in_interrupt++;
  VMAIN = 0x80;
  VMADD = word_address;
  while (words--)
    VMDATA = value;
  lcc_in_interrupt--;
}
