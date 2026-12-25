/* consoleDrawText writes the words of the text map. Without optimisation the
   one of PVSnesLib runs, otherwise loomcc's own. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir own host16
#include "loomcc-test.h"

extern u16 scr_txt_font_map[1024];
extern u8 txt_pal_adr;
extern u16 txt_vram_offset;
void consoleDrawText(u16 x, u16 y, char *f, ...);

/* The text at x, y, and nothing around it? Then clears the map. */
static int there(u16 x, u16 y, const char *want)
{
    u16 at = y * 32 + x, k;
    int good = 1;

    for (k = 0; k < 1024; ++k) {
        u16 word = 0x5a5a;

        if (k >= at && *want)
            word = (u8)(*want++ - 32) + txt_vram_offset + (txt_pal_adr << 8);
        if (scr_txt_font_map[k] != word)
            good = 0;
        scr_txt_font_map[k] = 0x5a5a;
    }
    return good;
}

int lives = 3;
int points = 12345;

int main(void)
{
    there(0, 0, "");
    consoleDrawText(4, 7, "HELLO, world~");
    CHECK(there(4, 7, "HELLO, world~"));
    txt_pal_adr = 0x24;
    txt_vram_offset = 0x100;
    consoleDrawText(31, 0, "LIVES %02d", lives);
    CHECK(there(31, 0, "LIVES 03"));
    consoleDrawText(0, 27, "%05u %s", points, "PTS");
    CHECK(there(0, 27, "12345 PTS"));
    consoleDrawText(2, 2, "");
    CHECK(there(2, 2, ""));
    return 0;
}
