/* The sprite functions, against a plain model of what they do. Without
   optimisation the ones of PVSnesLib run, otherwise loomcc's own. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir own host16
#include "loomcc-test.h"

extern u8 oamMemory[128 * 4 + 8 * 4];
void oamSet(u16 id, u16 x, u16 y, u8 priority, u8 hflip, u8 vflip, u16 tile, u8 palette);
void oamSetXY(u16 id, u16 x, u16 y);
void oamSetEx(u16 id, u8 size, u8 hide);
void oamSetAttr(u16 id, u16 x, u16 y, u16 tile, u8 attr);
void oamSetVisible(u16 id, u8 hide);
void oamSetGfxOffset(u16 id, u16 tile);
void oamFlip(u16 id, u8 hflip, u8 vflip);

static u8 model[128 * 4 + 8 * 4];

static u16 seed = 1;
static u16 any(void)
{
    seed = seed * 25173 + 13849;
    return seed ^ seed >> 7;
}

static void pair(u16 id, u8 bit, u8 to)
{
    u8 *p = model + 512 + id / 16;
    u8 mask = 1 << (id / 4 % 4 * 2 + bit);

    *p = to ? *p | mask : *p & ~mask;
}

static void at(u16 id, u16 x, u16 y)
{
    model[id] = x;
    model[id + 1] = y;
    pair(id, 0, x >> 8 & 1);
}

static void hidden(u16 id, u8 hide)
{
    if (hide) {
        model[id] = 1;
        model[id + 1] = 0xf0;
    }
    pair(id, 0, hide);
}

static u8 same(void)
{
    u16 k;

    for (k = 0; k < sizeof model; ++k)
        if (model[k] != oamMemory[k])
            return 0;
    return 1;
}

int main(void)
{
    u16 n, k;

    for (k = 0; k < sizeof model; ++k)
        model[k] = oamMemory[k] = any();
    for (n = 0; n < 200; ++n) {
        u16 id = (any() & 127) * 4, x = any(), y = any(), tile = any();
        u8 a = any(), h = any() & 1, v = any() >> 3 & 1;

        switch (n % 10) {
        case 0:
            oamSet(id, x, y, a & 3, h, v, tile & 511, a >> 5);
            at(id, x, y);
            model[id + 2] = tile;
            model[id + 3] = v << 7 | h << 6 | (a & 3) << 4 | a >> 5 << 1 | (tile >> 8 & 1);
            break;
        case 1:
            /* (Too large numbers run into each other.) */
            oamSet(id, x, y, a, h, a, tile, a);
            at(id, x, y);
            model[id + 2] = tile;
            model[id + 3] = (a & 1) << 7 | h << 6 | a << 4 | a << 1 | tile >> 8;
            break;
        case 2:
            oamSet(id, 300, 100, 3, 0, 0, 17, 0);
            at(id, 300, 100);
            model[id + 2] = 17;
            model[id + 3] = 0x30;
            break;
        case 3:
            oamSetXY(id, x, y);
            at(id, x, y);
            break;
        case 4:
            oamSetEx(id, h, v);
            hidden(id, v);
            pair(id, 1, h);
            break;
        case 5:
            oamSetEx(id, 1, 0);
            hidden(id, 0);
            pair(id, 1, 1);
            break;
        case 6:
            oamSetVisible(id, h);
            hidden(id, h);
            break;
        case 7:
            oamSetAttr(id, x, y, tile, a);
            at(id, x, y);
            model[id + 2] = tile;
            model[id + 3] = tile >> 8 | a;
            break;
        case 8:
            oamSetGfxOffset(id, tile);
            model[id + 2] = tile;
            model[id + 3] = (model[id + 3] & 0xfe) | (tile >> 8 & 1);
            break;
        default:
            oamFlip(id, h, a);
            model[id + 3] = (model[id + 3] & 0x3f) | h << 6 | (a != 0) << 7;
        }
        CHECK(same());
    }
    return 0;
}
