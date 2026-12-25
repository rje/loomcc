/* Lanternhold: a small role-playing game. */
#include "lanternhold.h"

struct place place;
struct talk talk;
struct menu menu;
u8 bag[ITEMS];
u32 gold;
u16 flags, steps, mode_time;
u8 mode, saved;

void walk_tick(void);

static u8 use_herb(struct hero *h)
{
    if (h->hp == h->hp_max && !(h->status & POISON)) return 0;
    h->hp = MIN(h->hp + 20 + h->level * 2, h->hp_max);
    h->status &= ~POISON;
    return 1;
}

static u8 use_tonic(struct hero *h)
{
    if (h->hp == h->hp_max) return 0;
    h->hp = h->hp_max;
    return 1;
}

static u8 use_flask(struct hero *h)
{
    if (h->mp == h->mp_max) return 0;
    h->mp = MIN(h->mp + 12, h->mp_max);
    return 1;
}

const struct item_info items[ITEMS] = {
    { "", 0, 0 },
    { "HERB", 8, use_herb },
    { "TONIC", 30, use_tonic },
    { "FLASK", 24, use_flask },
    { "IRON KEY", 0, 0 },
    { "OLD SWORD", 90, 0 },
    { "EMBER RING", 200, 0 },
};

void mode_set(u8 m)
{
    mode = m;
    mode_time = 0;
}

/* ---- the battery ---- */

static struct save slot;

static u32 sum_of(const struct save *s)
{
    const u8 *p = (const u8 *)s + sizeof(s->sum);
    u16 n = sizeof(*s) - sizeof(s->sum);
    u32 a = 1, b = 0;
    while (n--) {
        a = (a + *p++) % 65521UL;
        b = (b + a) % 65521UL;
    }
    return b << 16 | a;
}

void game_save(void)
{
    u8 i;
    for (i = 0; i < 2; i++) slot.party[i] = party[i];
    for (i = 0; i < ITEMS; i++) slot.bag[i] = bag[i];
    slot.gold = gold;
    slot.flags = flags;
    slot.place = place;
    slot.mark = 0x4c;
    slot.sum = sum_of(&slot);
    consoleCopySram((u8 *)&slot, sizeof(slot));
    saved = 1;
}

u8 game_load(void)
{
    u8 i;
    consoleLoadSram((u8 *)&slot, sizeof(slot));
    if (slot.mark != 0x4c || slot.sum != sum_of(&slot)) return 0;
    for (i = 0; i < 2; i++) party[i] = slot.party[i];
    for (i = 0; i < ITEMS; i++) bag[i] = slot.bag[i];
    gold = slot.gold;
    flags = slot.flags;
    place = slot.place;
    return 1;
}

static void game_new(void)
{
    u8 i;
    for (i = 0; i < 2; i++) hero_start(&party[i], i);
    for (i = 0; i < ITEMS; i++) bag[i] = 0;
    bag[HERB] = 2;
    gold = 25;
    flags = 0;
    place.x = 7 * 16;
    place.y = 6 * 16;
    place.room = 0;
    place.dir = 1;
    place.left = place.frame = 0;
}

static void title(void)
{
    u8 i;
    if (mode_time == 1) {
        text_at(10, 8, 1, "LANTERNHOLD");
        saved = game_load();
        text_at(9, 14, 0, saved ? "START: GO ON\n\nSELECT: ANEW" : "PRESS START");
    }
    if (mode_time > 3 && (pressed & (KEY_START | KEY_SELECT))) {
        if (!saved || (pressed & KEY_SELECT)) game_new();
        seed = 0x3a7d ^ mode_time;
        steps = 0;
        if (pad & KEY_L) { /* for testing: beside the king, with something of everything */
            game_new();
            place.room = 5;
            place.x = 7 * 16;
            place.y = 9 * 16;
            bag[HERB] = bag[TONIC] = bag[FLASK] = 3;
            if (pad & KEY_R)
                for (i = 0; i < 2; i++) hero_learn(&party[i], 900);
            party[0].status = POISON;
            game_save();
        }
        text_clear();
        room_draw();
        mode_set(WALK);
    }
}

static void menu_tick(void)
{
    u8 i, row = 0;
    static u8 rows[ITEMS];
    if (pressed & (KEY_X | KEY_B)) {
        text_clear();
        mode_set(WALK);
        return;
    }
    if (pressed & (KEY_LEFT | KEY_RIGHT)) menu.who ^= 1;
    if (mode_time == 1) text_box(1, 1, 30, 22);
    for (i = 1; i < ITEMS; i++)
        if (bag[i]) rows[row++] = i;
    if (row == 0) {
        text_at(4, 9, 0, "THE BAG IS EMPTY");
        return;
    }
    if (kit_repeat(KEY_DOWN)) menu.cursor++;
    if (kit_repeat(KEY_UP)) menu.cursor += row - 1;
    menu.cursor %= row;
    if (pressed & KEY_A) {
        u8 it = rows[menu.cursor];
        if (items[it].use && items[it].use(&party[menu.who])) bag[it]--;
    }
    if (pressed || mode_time < 3) {
        for (i = 0; i < 2; i++) {
            const struct hero *h = &party[i];
            text_format(3 + i * 14, 3, i == menu.who ? 1 : 0, "%s L%d  ", hero_names[i], h->level);
            text_format(3 + i * 14, 4, 0, "HP %d/%d  ", h->hp, h->hp_max);
            text_format(3 + i * 14, 5, 0, "MP %d/%d  ", h->mp, h->mp_max);
            text_format(3 + i * 14, 6, 0, "XP %l/%l ", h->xp, xp_for(h->level));
        }
        for (i = 0; i < ITEMS; i++) {
            text_at(3, 9 + i, 0, "                   ");
            if (i < row)
                text_format(3, 9 + i, i == menu.cursor ? 1 : 0, "%c%s X%d", i == menu.cursor ? '>' : ' ', items[rows[i]].name, bag[rows[i]]);
        }
        text_format(3, 20, 2, "COINS %l  ", gold);
    }
}

static void world_draw(void)
{
    static const u8 look[4] = { S_HERO_DOWN, S_HERO_UP, S_HERO_SIDE, S_HERO_SIDE };
    static const struct { char c; u8 tile, pal; } folk[4] = {
        { 'f', S_FOLK, 0 }, { 'g', S_FOLK, 1 }, { 'n', S_KNIGHT, 1 }, { 'k', S_KING, 1 },
    };
    u8 x, y, i;
    static u8 fx[4], fy[4], known = 255;
    if (known != place.room) {
        known = place.room;
        for (i = 0; i < 4; i++) {
            fx[i] = 255;
            for (y = 0; y < ROOM_H; y++)
                for (x = 0; x < ROOM_W; x++)
                    if (rooms[known][y][x] == folk[i].c) {
                        fx[i] = x;
                        fy[i] = y;
                    }
        }
    }
    sprite(place.x, place.y - 2, look[place.dir], ATTR(0, 2) | (place.dir == 2 || (place.dir < 2 && (place.frame & 4)) ? FLIP_X : 0), 1);
    for (i = 0; i < 4; i++)
        if (fx[i] != 255 && cell(known, fx[i], fy[i]) == folk[i].c)
            sprite(fx[i] * 16, fy[i] * 16 - ((game_tick >> 4) & 1), folk[i].tile, ATTR(folk[i].pal, 2), 1);
}

int main(void)
{
    kit_video();
    bgSetDisable(1);
    mode_set(TITLE);
    setScreenOn();
    while (1) {
        kit_frame();
        mode_time++;
        switch (mode) {
        case TITLE:
            title();
            break;
        case WALK:
            walk_tick();
            break;
        case TALK:
            talk_tick();
            break;
        case MENU:
            menu_tick();
            break;
        case FIGHT:
            fight_tick();
            break;
        case LOST:
        case WON:
            if (mode_time == 1) {
                text_at(8, 10, mode == WON ? 1 : 3, mode == WON ? "THE HOLD IS LIT" : "THE LIGHT FAILS");
                text_format(8, 14, 0, "MARA L%d TOBIN L%d", party[0].level, party[1].level);
            }
            if (mode_time > 60 && (pressed & (KEY_START | KEY_A))) {
                text_clear();
                mode_set(TITLE);
            }
            break;
        }
        if (mode == WALK || mode == TALK) world_draw();
        if (mode == FIGHT) fight_draw();
        sprites_end();
        game_tick++;
    }
    return 0;
}
