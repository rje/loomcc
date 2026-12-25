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

/* The mice: start.asm calls lcc_mice after the console has read the pads. The
   next 16 bits say how far a mouse went, each byte with its sign apart. */
extern void (*volatile lcc_mice)(void);
static volatile uint16_t mouse_right[2], mouse_down[2]; /* since the start */
static volatile uint8_t mouse_held[2], mouse_speed[2];  /* wanted speed + 1 */

#pragma loomcc interrupt(read_mice)
static void read_mice(void) {
  uint8_t port, k, turn = 0;
  for (port = 0; port < 2; port++) {
    uint16_t report = SNES_REG16(0x4218 + port * 2), way = 0;
    uint8_t far;
    if ((report & 0xf) != 1) {
      mouse_held[port] = 0;
      continue;
    }
    mouse_held[port] = (report >> 6 & 3) | MOUSE_THERE;
    if (mouse_speed[port] && (report >> 4 & 3) + 1 != mouse_speed[port])
      turn |= 1 << port;
    /* Some take 170 master clocks to have the next bit: this takes over 200. */
    for (k = 0; k < 16; k++) {
      way = way << 1 | (SNES_REG8(0x4016 + port) & 1);
    }
    far = way >> 8 & 0x7f;
    mouse_down[port] += way & 0x8000 ? -far : far;
    far = way & 0x7f;
    mouse_right[port] += way & 0x80 ? -far : far;
  }
  if (turn) {
    /* Each read before the strobe ends is a step to the next speed. */
    JOYSER0 = 1;
    if (turn & 1)
      JOYSER0;
    if (turn & 2)
      JOYSER1;
    JOYSER0 = 0;
  }
}

uint8_t snes_mouse(uint8_t port, int16_t *x, int16_t *y) {
  static uint16_t right[2], down[2];
  uint16_t now = mouse_right[port];
  if (!lcc_mice) {
    lcc_in_interrupt++;
    lcc_mice = read_mice;
    lcc_in_interrupt--;
  }
  *x += now - right[port];
  right[port] = now;
  now = mouse_down[port];
  *y += now - down[port];
  down[port] = now;
  return mouse_held[port];
}

void snes_mouse_speed(uint8_t port, uint8_t speed) {
  mouse_speed[port] = speed + 1;
}

uint8_t snes_five_pads(uint16_t pads[5]) {
  static uint16_t now[5];
  uint16_t frame;
  uint8_t there, k, bits;
  do {
    /* (The console reads them, too, at the start of vertical blanking.) */
    while (HVBJOY & 1)
      ;
    frame = snes_frames;
    there = 1;
    JOYSER0 = 1;
    for (k = 0; k < 8; k++)
      if (!(JOYSER1 & 2))
        there = 0;
    JOYSER0 = 0;
    for (k = 0; k < 16; k++) {
      bits = JOYSER0;
      now[0] = now[0] << 1 | (bits & 1);
      bits = JOYSER1;
      now[1] = now[1] << 1 | (bits & 1);
      now[2] = now[2] << 1 | (bits >> 1 & 1);
    }
    WRIO = 0x7f;
    for (k = 0; k < 16; k++) {
      bits = JOYSER1;
      now[3] = now[3] << 1 | (bits & 1);
      now[4] = now[4] << 1 | (bits >> 1 & 1);
    }
    WRIO = 0xff;
  } while (frame != snes_frames);
  for (k = 0; k < 5; k++) /* a mouse or nothing is no joypad */
    pads[k] = now[k] & 0xf || k > 1 && !there ? 0 : now[k];
  return there;
}
