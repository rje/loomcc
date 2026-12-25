#include "kit.h"
#include <stdarg.h>
#include "art.h"

u16 game_tick;
u16 pad, pressed;
u16 seed;
static u16 held;

static u16 text_map[32 * 32];
static u8 text_dirty[28]; /* rows to copy */
static u8 text_waiting;

struct copy { const u8 *src; u16 vram, size; u8 vertical, used; };
static struct copy copies[8];
static u8 copies_waiting;

static u8 sprites_now, sprites_before;

static const u8 quarter[65] = {
    0, 6, 13, 19, 25, 31, 38, 44, 50, 56, 62, 68, 74, 80, 86, 92, 98, 104, 109, 115, 121, 126,
    132, 137, 142, 147, 152, 157, 162, 167, 172, 177, 181, 185, 190, 194, 198, 202, 206, 209, 213, 216,
    220, 223, 226, 229, 231, 234, 237, 239, 241, 243, 245, 247, 248, 250, 251, 252, 253, 254, 255, 255,
    255, 255, 255,
};

s16 sine(u8 a)
{
    u8 i = a & 63;
    s16 v;
    if (a & 64) i = 64 - i;
    v = i == 64 ? 256 : quarter[i];
    return a & 128 ? -v : v;
}

u16 rnd(void)
{
    seed ^= seed << 7;
    seed ^= seed >> 9;
    seed ^= seed << 8;
    return seed;
}

u16 rnd_below(u16 n)
{
    return (u16)(((u32)rnd() * n) >> 16);
}

u16 root(u32 v)
{
    u32 bit = 1UL << 30, r = 0;
    while (bit > v) bit >>= 2;
    while (bit) {
        if (v >= r + bit) {
            v -= r + bit;
            r = (r >> 1) + bit;
        } else
            r >>= 1;
        bit >>= 2;
    }
    return (u16)r;
}

u8 direction(s16 dx, s16 dy)
{
    u16 x = ABS(dx), y = ABS(dy);
    u8 a;
    if (!x && !y) return 0;
    /* A straight line is close enough to the arc tangent. */
    if (x >= y) a = (u8)(((u32)y * 32) / x);
    else a = (u8)(64 - ((u32)x * 32) / y);
    if (dx < 0) a = 128 - a;
    if (dy < 0) a = -a;
    return a;
}

/* ---- text ---- */

void text_clear(void)
{
    u16 i;
    for (i = 0; i < COUNT(text_map); i++) text_map[i] = 0x2000;
    for (i = 0; i < 28; i++) text_dirty[i] = 1;
    text_waiting = 28;
}

static void put(u8 x, u8 y, u8 pal, char c)
{
    u16 v;
    u16 *at;
    if (x >= 32 || y >= 28) return;
    if (c >= 'a' && c <= 'z') c -= 32;
    v = 0x2000 | (u16)pal << 10 | (u8)(c - 32);
    at = &text_map[(y << 5) + x];
    if (*at != v) {
        *at = v;
        if (!text_dirty[y]) {
            text_dirty[y] = 1;
            text_waiting++;
        }
    }
}

void text_at(u8 x, u8 y, u8 pal, const char *s)
{
    u8 left = x;
    for (; *s; s++) {
        if (*s == '\n') {
            x = left;
            y++;
        } else
            put(x++, y, pal, *s);
    }
}

void text_number(u8 x, u8 y, u8 pal, u32 v, u8 width)
{
    do {
        width--;
        put(x + width, y, pal, (char)('0' + (u8)(v % 10)));
        v /= 10;
    } while (width && v);
    while (width--) put(x + width, y, pal, ' ');
}

void text_box(u8 x, u8 y, u8 w, u8 h)
{
    u8 i, j;
    for (j = 0; j < h; j++)
        for (i = 0; i < w; i++) {
            char c = ' ';
            if (j == 0 || j == h - 1) c = i == 0 || i == w - 1 ? '+' : '-';
            else if (i == 0 || i == w - 1) c = '!';
            put(x + i, y + j, 0, c);
        }
}

void text_format(u8 x, u8 y, u8 pal, const char *fmt, ...)
{
#ifndef HOST /* lli has no va_arg; the pictures show what this does */
    char digits[12];
    u8 n;
    va_list ap;
    va_start(ap, fmt);
    for (; *fmt; fmt++) {
        u32 v = 0;
        if (*fmt != '%') {
            put(x++, y, pal, *fmt);
            continue;
        }
        switch (*++fmt) {
        case 's': {
            const char *s = va_arg(ap, const char *);
            while (*s) put(x++, y, pal, *s++);
            continue;
        }
        case 'c':
            put(x++, y, pal, (char)va_arg(ap, int));
            continue;
        case 'd': {
            s16 d = va_arg(ap, int);
            if (d < 0) {
                put(x++, y, pal, '-');
                v = (u16)-d;
            } else
                v = d;
            break;
        }
        case 'u':
            v = (u16)va_arg(ap, unsigned);
            break;
        case 'l':
            v = va_arg(ap, u32);
            break;
        default:
            put(x++, y, pal, *fmt);
            continue;
        }
        n = 0;
        do {
            digits[n++] = '0' + (char)(v % 10);
            v /= 10;
        } while (v);
        while (n) put(x++, y, pal, digits[--n]);
    }
    va_end(ap);
#endif
}

/* Chosen before the wait: there is little time after it. */
static u8 text_rows[4];

static u8 text_choose(u8 most)
{
    u8 y, n = 0;
    for (y = 0; y < 28 && n < most && text_waiting; y++)
        if (text_dirty[y]) {
            text_dirty[y] = 0;
            text_waiting--;
            text_rows[n++] = y;
        }
    return n;
}

/* ---- sprites ---- */

void sprite(s16 x, s16 y, u16 tile, u8 attr, u8 large)
{
    u8 *o, *hi;
    u8 shift;
    if (x <= -32 || x >= 256 || y <= -32 || y >= 224 || sprites_now >= 128) return;
    o = &oamMemory[(u16)sprites_now << 2];
    o[0] = (u8)x;
    o[1] = (u8)y;
    o[2] = (u8)tile;
    o[3] = attr | (tile >> 8 & 1);
    hi = &oamMemory[512 + (sprites_now >> 2)];
    shift = (sprites_now & 3) << 1;
    *hi = (*hi & ~(3 << shift)) | ((x < 0 ? 1 : 0) | (large ? 2 : 0)) << shift;
    sprites_now++;
}

void sprites_end(void)
{
    u8 i;
    for (i = sprites_now; i < sprites_before; i++) oamMemory[((u16)i << 2) + 1] = 240;
    sprites_before = sprites_now;
    sprites_now = 0;
}

/* ---- each frame ---- */

void copy_later(const void *src, u16 vram, u16 size, u8 vertical)
{
    struct copy *c;
    if (copies_waiting >= COUNT(copies)) return;
    c = &copies[copies_waiting++];
    c->src = src;
    c->vram = vram;
    c->size = size;
    c->vertical = vertical;
}

void kit_frame(void)
{
    u8 i, rows = text_choose(copies_waiting > 2 ? 2 : 4);
    struct copy *c = copies;
    u16 before = pad;
    WaitForVBlank();
    for (i = 0; i < copies_waiting; i++, c++)
        dmaCopyVram7((u8 *)c->src, c->vram, c->size, c->vertical ? 0x81 : 0x80, 0x1801);
    copies_waiting = 0;
    while (rows--) {
        u16 at = (u16)text_rows[rows] << 5;
        dmaCopyVram((u8 *)&text_map[at], VRAM_TEXT + at, 64);
    }
    pad = padsCurrent(0);
    pressed = pad & ~before;
    if (pad && pad == before) held++;
    else held = 0;
}

u8 kit_repeat(u16 mask)
{
    if (pressed & mask) return 1;
    return (pad & mask) && held > 16 && (held & 3) == 0;
}

void kit_video(void)
{
    u16 i;
    setBrightness(0);
    bgInitTileSet(1, (u8 *)art_tiles, (u8 *)art_colours, 0, art_tiles_size, art_colours_size, BG_16COLORS, VRAM_TILES);
    bgSetGfxPtr(0, VRAM_TILES);
    dmaCopyVram((u8 *)art_font, VRAM_FONT, art_font_size);
    dmaCopyVram((u8 *)art_sprites, VRAM_SPRITES, art_sprites_size);
    dmaCopyCGram((u8 *)art_sprite_colours, 128, art_sprite_colours_size);
    bgSetGfxPtr(2, VRAM_FONT);
    bgSetMapPtr(0, VRAM_BG1, SC_64x32);
    bgSetMapPtr(1, VRAM_BG2, SC_32x32);
    bgSetMapPtr(2, VRAM_TEXT, SC_32x32);
    oamInitGfxAttr(VRAM_SPRITES, OBJ_SIZE8_L16);
    setMode(BG_MODE1, BG3_MODE1_PRIORITY_HIGH);
    for (i = 0; i < 544; i++) oamMemory[i] = i < 512 && (i & 3) == 1 ? 240 : 0;
    text_clear();
    dmaCopyVram((u8 *)text_map, VRAM_TEXT, sizeof(text_map));
    for (i = 0; i < 28; i++) text_dirty[i] = 0;
    text_waiting = 0;
}
