/* For record.py: plays the presses it is given as "TICK KEYS" lines and prints
   the goal after TICKS (given first), or what it was when it dropped. */
#include <stdio.h>
#include <stdlib.h>
#include "game_under_test.h" /* the game's header, GOAL */

u16 pad_keys[5];
u8 oamMemory[128 * 4 + 8 * 4];
vuint8 host_register;
static u8 sram[0x2000];
static struct { unsigned tick, keys; } pads[20000];
static unsigned count, ticks;

void consoleCopySram(u8 *source, u16 size) { for (unsigned i = 0; i < size; i++) sram[i] = source[i]; }
void consoleLoadSram(u8 *dest, u16 size) { for (unsigned i = 0; i < size; i++) dest[i] = sram[i]; }

void WaitForVBlank(void)
{
    static unsigned next;
    if (!ticks) {
        if (scanf("%u", &ticks) != 1) exit(2);
        while (scanf("%u %u", &pads[count].tick, &pads[count].keys) == 2) count++;
    }
    if (game_tick >= ticks) {
        printf("%lld\n", (long long)(GOAL));
        exit(0);
    }
    while (next < count && pads[next].tick <= game_tick) pad_keys[0] = pads[next++].keys;
}
