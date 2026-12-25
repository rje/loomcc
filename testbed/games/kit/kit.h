/* What the games share: text on BG3, sprites, copies in vertical blanking,
   random numbers and tables. */
#ifndef KIT_H
#define KIT_H
#include <snes.h>

#define VRAM_TILES 0x2000 /* BG1 and BG2 */
#define VRAM_FONT 0x4000
#define VRAM_TEXT 0x4800
#define VRAM_BG1 0x5000 /* 64x32 */
#define VRAM_BG2 0x5800
#define VRAM_SPRITES 0x6000

#define ATTR(pal, prio) (((prio) << 4) | ((pal) << 1))
#define FLIP_X 0x40
#define FLIP_Y 0x80

#define ABS(v) ((v) < 0 ? -(v) : (v))
#define MIN(a, b) ((a) < (b) ? (a) : (b))
#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

extern u16 game_tick; /* the last thing a game changes in a tick */
extern u16 pad, pressed;
extern u16 seed;

void kit_video(void);      /* screen off, all graphics loaded, mode 1 */
void kit_frame(void);      /* waits for vertical blanking, then copies and reads the pad */
u8 kit_repeat(u16 mask);   /* pressed, or held for long */

u16 rnd(void);
u16 rnd_below(u16 n);
s16 sine(u8 angle);        /* -256 to 256 */
#define cosine(a) sine((u8)((a) + 64))
u16 root(u32 v);
u8 direction(s16 dx, s16 dy); /* the angle of a vector */

void text_clear(void);
void text_at(u8 x, u8 y, u8 pal, const char *s);
void text_number(u8 x, u8 y, u8 pal, u32 v, u8 width);
void text_box(u8 x, u8 y, u8 w, u8 h);
void text_format(u8 x, u8 y, u8 pal, const char *fmt, ...); /* %d %u %l %s %c %% */

void sprite(s16 x, s16 y, u16 tile, u8 attr, u8 large);
void sprites_end(void);

void copy_later(const void *src, u16 vram, u16 size, u8 vertical);
#endif
