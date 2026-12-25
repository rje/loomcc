/* A picture and a sprite, straight from PNG files:
     loomcc --standalone picture.c -o picture.sfc  */
#include <snesio.h>

const uint8_t night_tiles[] = {
#embed "night.png" loomcc::unique_tiles(4)
};
const uint16_t night_map[] = {
#embed "night.png" loomcc::map(4)
};
const uint16_t night_palette[] = {
#embed "night.png" loomcc::palette(4)
};
/* 128 pixels wide: 16 tiles in a row, as sprites of 16 by 16 pixels need them. */
const uint8_t bird_tiles[] = {
#embed "bird.png" loomcc::tiles(4)
};
const uint16_t bird_palette[] = {
#embed "bird.png" loomcc::palette(4)
};

#define TILES 0x0000u   /* addresses in video memory, in words */
#define MAP 0x5000u
#define SPRITES 0x6000u

struct object {
  uint8_t x, y, tile, attributes;
};
static union {
  struct object at[128];
  uint8_t bytes[544];
} objects;

int main(void)
{
  uint16_t x = 40, y = 100;
  uint8_t k;

  BGMODE = 1;
  BG1SC = MAP >> 8;
  BG12NBA = TILES >> 12;
  OBSEL = SPRITES >> 13 | 0x00;         /* sprites of 8 by 8 and 16 by 16 */
  snes_to_vram(TILES, night_tiles, sizeof night_tiles);
  snes_to_vram(MAP, night_map, sizeof night_map);
  snes_to_vram(SPRITES, bird_tiles, sizeof bird_tiles);
  snes_to_cgram(0, night_palette, sizeof night_palette);
  snes_to_cgram(128, bird_palette, sizeof bird_palette);
  BG1VOFS = 0xff;                       /* (the first line is never shown) */
  BG1VOFS = 0xff;
  TM = 0x11;                            /* layer 1 and sprites */

  for (k = 0; k < 128; k++) objects.at[k].y = 240;
  objects.bytes[512] = 2;               /* the first one is large */
  INIDISP = 15;
  for (;;) {
    if (snes_pad[0] & PAD_LEFT && x > 0) x--;
    if (snes_pad[0] & PAD_RIGHT && x < 240) x++;
    if (snes_pad[0] & PAD_UP && y > 0) y--;
    if (snes_pad[0] & PAD_DOWN && y < 208) y++;
    objects.at[0].x = x;
    objects.at[0].y = y;
    objects.at[0].tile = snes_frames & 8 ? 2 : 0;
    objects.at[0].attributes = 0x30;    /* in front of the layers */
    snes_wait();
    snes_to_oam(&objects);
  }
}
