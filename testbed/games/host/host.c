/* Runs a game's C without a console: holds the buttons of the script and
   prints a hash of each watched variable after each tick. */
#include "game_under_test.h" /* the game's header, REGIONS, PADS, TICKS, DUMP */

int putchar(int);
void exit(int);

u16 pad_keys[5];
u8 oamMemory[128 * 4 + 8 * 4];
static u8 sram[0x2000];

static const struct { void *at; u16 size; } regions[] = { REGIONS };
static const struct { u16 tick, keys; } pads[] = { PADS };

static void hex(unsigned long long v, u8 digits)
{
    while (digits--) putchar("0123456789abcdef"[(u8)(v >> digits * 4) & 15]);
}

void consoleCopySram(u8 *source, u16 size)
{
    u16 i;
    for (i = 0; i < size; i++) sram[i] = source[i];
}

void consoleLoadSram(u8 *dest, u16 size)
{
    u16 i;
    for (i = 0; i < size; i++) dest[i] = sram[i];
}

void WaitForVBlank(void)
{
    static u16 next, last;
    u16 i, j;
    if (game_tick != last) {
        last = game_tick;
        putchar('t');
        for (i = 0; i < sizeof regions / sizeof regions[0]; i++) {
            const u8 *p = regions[i].at;
            unsigned long long h = 0xcbf29ce484222325ULL;
            for (j = 0; j < regions[i].size; j++) h = (h ^ p[j]) * 0x100000001b3ULL;
            putchar(' ');
            hex(h, 16);
            if (last == DUMP) {
                putchar(':');
                for (j = 0; j < regions[i].size; j++) hex(p[j], 2);
            }
        }
        putchar('\n');
        if (last == TICKS) exit(0);
    } else if (!last) { /* the sizes come first */
        static u8 told;
        if (!told) {
            told = 1;
            putchar('s');
            for (i = 0; i < sizeof regions / sizeof regions[0]; i++) {
                putchar(' ');
                hex(regions[i].size, 4);
            }
            putchar('\n');
        }
    }
    while (next < sizeof pads / sizeof pads[0] && pads[next].tick <= last) pad_keys[0] = pads[next++].keys;
}
