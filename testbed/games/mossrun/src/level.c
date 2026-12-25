/* The map: made from pieces, drawn a column at a time as it scrolls in. */
#include "mossrun.h"

u8 level[LEVEL_H][LEVEL_W];
static u16 column[4][28];
static u8 column_next;
static s16 drawn_to; /* the first column of 8 pixels right of the ones drawn */
static u16 patch[2][2];

static const u8 cell_flags[CELLS] = { 0, SOLID, SOLID, SOLID, DEADLY, CLIMB, SOLID, TAKE, TAKE, TAKE };
static const u16 cell_tile[CELLS] = { T_EMPTY, T_GRASS, T_DIRT, T_STONE, T_SPIKES, T_LADDER, T_CRATE, T_COIN, T_FLAG, T_DOOR };

static void ground(u8 x, u8 w, u8 top)
{
    u8 i, y;
    for (i = x; i < x + w && i < LEVEL_W; i++) {
        level[top][i] = GRASS;
        for (y = top + 1; y < LEVEL_H; y++) level[y][i] = DIRT;
    }
}

static void coins_over(u8 x, u8 w, u8 y)
{
    while (w--) level[y][x + w] = COIN;
}

/* Puts one piece at x and returns its width. *top is the height of the ground
   it starts from, and is left at the one it ends on. */
static u8 piece(u8 kind, u8 x, u8 *top)
{
    u8 t = *top, i;
    switch (kind) {
    case 0: /* flat, with coins */
        ground(x, 8, t);
        coins_over(x + 2, 4, t - 3);
        spawn(SLUG, (x + 5) * 16, (t - 1) * 16);
        return 8;
    case 1: /* a pit */
        ground(x, 2, t);
        ground(x + 5, 3, t);
        level[t - 3][x + 3] = COIN;
        return 8;
    case 2: /* steps */
        for (i = 0; i < 4; i++) ground(x + i * 2, 2, t - i);
        *top = t - 3 < 7 ? 11 : t - 3;
        if (*top == 11) {
            ground(x + 8, 2, 11);
            return 10;
        }
        return 8;
    case 3: /* spikes between stones */
        ground(x, 8, t);
        level[t - 1][x + 2] = STONE;
        level[t - 1][x + 3] = SPIKES;
        level[t - 1][x + 4] = SPIKES;
        level[t - 1][x + 5] = STONE;
        return 8;
    case 4: /* a ladder to a ledge */
        ground(x, 10, t);
        for (i = 1; i <= 5; i++) level[t - i][x + 2] = LADDER;
        for (i = 3; i < 9; i++) level[t - 5][x + i] = STONE;
        coins_over(x + 4, 4, t - 6);
        spawn(FROG, (x + 7) * 16, (t - 1) * 16);
        return 10;
    case 5: /* crates */
        ground(x, 7, t);
        for (i = 0; i < 3; i++) {
            u8 k = i;
            do level[t - 1 - k][x + 2 + i] = CRATE;
            while (k--);
        }
        return 7;
    default: /* bats */
        ground(x, 9, t);
        spawn(BAT, (x + 4) * 16, (t - 5) * 16);
        spawn(GEM, (x + 6) * 16, (t - 2) * 16);
        return 9;
    }
}

void level_make(u8 n)
{
    u8 x = 0, top = 11, last = 255, x1, y;
    for (y = 0; y < LEVEL_H; y++)
        for (x1 = 0; x1 < LEVEL_W; x1++) level[y][x1] = AIR;
    for (x1 = 0; x1 < COUNT(enemies); x1++) enemies[x1].kind = NONE;
    seed = 0x1234 + n * 0x0137;
    ground(0, 6, top);
    x = 6;
    while (x < LEVEL_W - 16) {
        u8 k = rnd_below(7);
        if (k == last) k = k == 6 ? 0 : k + 1;
        last = k;
        x += piece(k, x, &top);
        if (x >= 60 && x < 70) level[top - 1][x - 1] = FLAG;
    }
    ground(x, LEVEL_W - x, top);
    level[top - 1][LEVEL_W - 4] = DOOR;
}

u8 cell_at(s16 x, s16 y)
{
    if (x < 0 || x >= LEVEL_W * 16) return STONE;
    if (y < 0 || y >= LEVEL_H * 16) return AIR;
    return level[y >> 4][x >> 4];
}

u8 flags_at(s16 x, s16 y)
{
    return cell_flags[cell_at(x, y)];
}

static u16 tile_at(u16 tx, u8 ty)
{
    u8 c = level[ty >> 1][tx >> 1];
    return c ? 0x0400 | (cell_tile[c] + (tx & 1) + ((ty & 1) << 1)) : 0;
}

static u16 make_column(u16 tx)
{
    u16 *c = column[column_next];
    u16 at = VRAM_BG1 + (tx & 31) + (tx & 32 ? 0x400 : 0);
    u8 y;
    for (y = 0; y < 28; y++) c[y] = tile_at(tx, y);
    return at;
}

static void draw_column(u16 tx)
{
    u16 at;
    if (tx >= LEVEL_W * 2) return;
    at = make_column(tx);
    copy_later(column[column_next], at, sizeof(column[0]), 1);
    column_next = (column_next + 1) & 3;
}

/* With the screen off. */
void level_draw_all(void)
{
    s16 tx = camera >> 3;
    u8 i;
    for (i = 0; i < 34 && tx + i < LEVEL_W * 2; i++) {
        u16 at = make_column(tx + i);
        dmaCopyVram7((u8 *)column[column_next], at, sizeof(column[0]), 0x81, 0x1801);
    }
    drawn_to = tx + 34;
}

void level_scroll(void)
{
    s16 want = (camera >> 3) + 34;
    if (want > drawn_to) draw_column(drawn_to++);
    else if (want < drawn_to) draw_column(--drawn_to - 34);
}

void level_set(u8 cx, u8 cy, u8 cell)
{
    static u8 turn;
    u16 tx = cx * 2, at;
    level[cy][cx] = cell;
    if (cell != AIR) return;
    at = VRAM_BG1 + (tx & 31) + (tx & 32 ? 0x400 : 0) + ((u16)cy << 6);
    turn ^= 1;
    patch[turn][0] = patch[turn][1] = 0;
    copy_later(patch[turn], at, 4, 0);
    copy_later(patch[turn], at + 32, 4, 0);
}
