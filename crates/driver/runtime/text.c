/* What of PVSnesLib writes numbers and text, in less time: most of the
 * library's is spent dividing 32-bit numbers. A program has those functions that
 * it calls. */
#include "format.h"

/* The library's. */
extern u16 scr_txt_font_map[];
extern volatile u8 scr_txt_dirty;
extern u8 txt_pal_adr;
extern u16 txt_vram_offset;

int sprintf(char *to, const char *f, ...)
{
    va_list args;
    int count;

    va_start(args, f);
    count = format(to, 0xffff, f, args);
    va_end(args);
    return count;
}

/* One piece of code for the text around the first number and the rest. */
#define DRAW(from, end)                     \
    for (; (c = *from) != 0 && c != end; ++from) \
        if (c != 13)                        \
            *to++ = tile + (u8)(c - 32)

void consoleDrawText(u16 x, u16 y, char *f, ...)
{
    u16 *to = &scr_txt_font_map[y * 32 + x];
    u16 tile = txt_vram_offset + (txt_pal_adr << 8);
    u8 c;

    /* (Not to be shown while it is written.) */
    scr_txt_dirty = 2;
    DRAW(f, '%');
    if (c) {
        char text[128];
        const char *from = text;
        va_list args;

        va_start(args, f);
        format(text, sizeof text - 1, f, args);
        va_end(args);
        DRAW(from, 0);
    }
    scr_txt_dirty = 1;
}
