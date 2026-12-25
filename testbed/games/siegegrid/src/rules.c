#include "siege.h"

struct unit units[UNITS];
u8 terrain[CELLS];
struct game game;

static s8 cut(const struct unit *from, const struct unit *to);
static s8 shoot(const struct unit *from, const struct unit *to);
static s8 charge(const struct unit *from, const struct unit *to);
static s8 burn(const struct unit *from, const struct unit *to);

const struct kind_info kinds[KINDS] = {
    [SWORDSMAN] = { "SWORD", 24, 9, 5, 4, 1, 1, S_SWORD, cut },
    [ARCHER] = { "BOW", 17, 8, 2, 4, 2, 3, S_BOW, shoot },
    [KNIGHT] = { "LANCE", 28, 10, 6, 6, 1, 1, S_LANCE, charge },
    [MAGE] = { "MAGE", 14, 11, 1, 3, 1, 2, S_MAGE, burn },
};

static const s8 cover[6] = { 0, 2, 0, 0, 0, 3 };

static s8 cut(const struct unit *from, const struct unit *to)
{
    return kinds[from->kind].power + from->level - kinds[to->kind].guard - cover[terrain[to->cell]];
}

static s8 shoot(const struct unit *from, const struct unit *to)
{
    s8 d = cut(from, to);
    return terrain[from->cell] == HILLS ? d + 3 : to->kind == KNIGHT ? d - 2 : d;
}

static s8 charge(const struct unit *from, const struct unit *to)
{
    s8 d = cut(from, to);
    if (terrain[to->cell] == PLAIN || terrain[to->cell] == PATH) d += 3;
    return d;
}

static s8 burn(const struct unit *from, const struct unit *to)
{
    /* Armour does not help, water does. */
    s8 d = kinds[from->kind].power + from->level * 2 - 3;
    u8 c = to->cell;
    if ((c >= W && terrain[c - W] == LAKE) || (c < CELLS - W && terrain[c + W] == LAKE)) d -= 2;
    return d;
}

s8 strike(u8 who, u8 whom)
{
    s8 d = kinds[units[who].kind].blow(&units[who], &units[whom]);
    return MAX(1, d);
}

#ifdef HOST
u16 host_apart(u8 a, u8 b)
{
    s8 x = (a & 15) - (b & 15), y = (a >> 4) - (b >> 4);
    return ABS(x) + ABS(y);
}
void host_units(void)
{
    u8 i;
    for (i = 0; i < UNITS; i++) unit_tick(i);
}
#endif

u8 unit_at(u8 cell)
{
    u8 i;
    for (i = 0; i < UNITS; i++)
        if (units[i].hp > 0 && units[i].cell == cell) return i;
    return NOWHERE;
}

u8 alive(u8 team)
{
    u8 i, n = 0;
    for (i = 0; i < UNITS; i++) n += units[i].hp > 0 && units[i].team == team;
    return n;
}

void unit_tick(u8 i)
{
    struct unit *u = &units[i];
    s16 x = (u->cell & 15) << 4, y = (u->cell >> 4) << 4;
    if (u->x < x) u->x += 4;
    else if (u->x > x) u->x -= 4;
    if (u->y < y) u->y += 4;
    else if (u->y > y) u->y -= 4;
    if (u->shake) u->shake--;
}

static void blob(u8 what, u8 n)
{
    u8 c = CELL(3 + rnd_below(10), 1 + rnd_below(10));
    do {
        static const s8 way[4] = { 1, -1, W, -W };
        u8 to = c + way[rnd() >> 5 & 3];
        terrain[c] = what;
        if (to < CELLS && (to & 15) > 2 && (to & 15) < 13) c = to;
    } while (--n);
}

void war_start(void)
{
    static const u8 army[2][6] = {
        { SWORDSMAN, KNIGHT, ARCHER, MAGE, SWORDSMAN, ARCHER },
        { KNIGHT, SWORDSMAN, MAGE, ARCHER, SWORDSMAN, KNIGHT },
    };
    u8 i;
    for (i = 0; i < CELLS; i++) terrain[i] = PLAIN;
    for (i = 0; i < 4; i++) blob(WOOD, 7);
    blob(LAKE, 9);
    blob(HILLS, 6);
    blob(HILLS, 5);
    blob(STONE, 5);
    for (i = 0; i < W; i++) {
        u8 c = CELL(i, 5 + (i > 5) - (i > 11));
        terrain[c] = PATH;
    }
    for (i = 0; i < UNITS; i++) {
        struct unit *u = &units[i];
        u8 n = i % 6;
        u->team = i / 6;
        u->kind = army[u->team][n];
        u->level = u->team ? game.level : 1;
        u->hp = kinds[u->kind].hp;
        if (u->team && !game.level) u->hp -= 5;
        u->cell = CELL(u->team ? 15 - (n & 1) : n & 1, 2 + n + (n > 2));
        u->x = (u->cell & 15) << 4;
        u->y = (u->cell >> 4) << 4;
        u->done = u->shake = u->kills = 0;
    }
    game.turn = 1;
    game.team = 0;
    game.cursor = units[0].cell;
    game.chosen = game.target = NOWHERE;
    game.winner = NOWHERE;
}
