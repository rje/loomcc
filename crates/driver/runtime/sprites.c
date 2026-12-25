/* What PVSnesLib's small sprite functions do to its copy of the sprite table,
 * `oamMemory`, in C: they become part of the code around them, where most of
 * their arguments are known. A program has those of them that it calls.
 *
 * Four bytes for each sprite (x, y, tile, and the byte vhppccct); from byte
 * 512 on two bits for each: bit 8 of x, and whether it is a large one. `id` is
 * the sprite's place in the table, a multiple of 4. */
typedef unsigned char u8;
typedef unsigned short u16;

extern u8 oamMemory[];

#define WORD(at) (*(u16 *)&oamMemory[at])

/* The sprite's bits in the byte that it shares with three others. */
#define EACH(a, b, c, d) {a, a, a, a, b, b, b, b, c, c, c, c, d, d, d, d}
static const u8 right[16] = EACH(0x01, 0x04, 0x10, 0x40);
static const u8 not_right[16] = EACH(0xfe, 0xfb, 0xef, 0xbf);
static const u8 large[16] = EACH(0x02, 0x08, 0x20, 0x80);
static const u8 small_and_shown[16] = EACH(0xfc, 0xf3, 0xcf, 0x3f);

/* (Macros, for one piece of code. The bits are fetched before the byte, which
 * is read and written with one index then.) */
#define CHANGE(id, op, table)          \
    do {                               \
        u8 bits = (table)[(id) & 15];  \
        oamMemory[512 + ((id) >> 4)] op bits; \
    } while (0)
#define SET(id, table) CHANGE(id, |=, table)
#define CLEAR(id, table) CHANGE(id, &=, table)
#define PLACE(id, x, y)                \
    do {                               \
        WORD(id) = (u8)(x) | (y) << 8; \
        if ((x) & 0x100)               \
            SET(id, right);            \
        else                           \
            CLEAR(id, not_right);      \
    } while (0)

void oamSetXY(u16 id, u16 x, u16 y)
{
    PLACE(id, x, y);
}

void oamSet(u16 id, u16 x, u16 y, u8 priority, u8 hflip, u8 vflip, u16 tile, u8 palette)
{
    WORD(id + 2) = tile | (u8)(palette << 1 | priority << 4 | hflip << 6 | vflip << 7) << 8;
    PLACE(id, x, y);
}

void oamSetAttr(u16 id, u16 x, u16 y, u16 tile, u8 attr)
{
    WORD(id + 2) = tile | attr << 8;
    PLACE(id, x, y);
}

void oamFlip(u16 id, u8 hflip, u8 vflip)
{
    u8 now = oamMemory[id + 3] & 0x3f;

    if (hflip)
        now |= 0x40;
    if (vflip)
        now |= 0x80;
    oamMemory[id + 3] = now;
}

void oamSetGfxOffset(u16 id, u16 tile)
{
    oamMemory[id + 2] = (u8)tile;
    oamMemory[id + 3] = (oamMemory[id + 3] & 0xfe) | (u8)(tile >> 8 & 1);
}

/* (A hidden sprite is at x = -255, below the picture.) */
void oamSetVisible(u16 id, u8 hide)
{
    if (hide) {
        SET(id, right);
        WORD(id) = 0xf001;
    } else {
        CLEAR(id, not_right);
    }
}

void oamSetEx(u16 id, u8 size, u8 hide)
{
    CLEAR(id, small_and_shown);
    if (size)
        SET(id, large);
    if (hide) {
        SET(id, right);
        WORD(id) = 0xf001;
    }
}
