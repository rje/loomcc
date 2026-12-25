/* Runs a game's C without a console: holds the buttons of the script and
   writes the bytes of each watched variable after each tick. */
#include "game_under_test.h" /* the game's header, REGIONS, PADS, TICKS */

long long write(long long file, const void *from, long long n);
void exit(int);

u16 pad_keys[5];
u8 oamMemory[128 * 4 + 8 * 4];
vuint8 host_register;
static u8 sram[0x2000];

static const struct { void *at; u16 size; } regions[] = { REGIONS };
static const struct { u16 tick, keys; } pads[] = { PADS };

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
    u16 i;
    if (game_tick != last) {
        last = game_tick;
        for (i = 0; i < sizeof regions / sizeof regions[0]; i++) write(1, regions[i].at, regions[i].size);
        if (last == TICKS) exit(0);
    } else if (!next) /* before the first tick: the sizes */
        for (i = 0; i < sizeof regions / sizeof regions[0]; i++) write(1, &regions[i].size, 2);
    while (next < sizeof pads / sizeof pads[0] && pads[next].tick <= last) pad_keys[0] = pads[next++].keys;
}
