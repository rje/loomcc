/* The rooms and what people say in them. */
#include "lanternhold.h"

const char *const rooms[ROOMS][ROOM_H] = {
    { "TTTTTTTTTTTTTTTT", "T,,,,,,,,,,,,,,T", "T,###,,,,,TT,,,T", "T,###,,f,,T,,,,T", "T,,,,,,,,,,,,,,T", "T,,,,,,,,,,,,,,T",
      "T,,ww,,,,,,,,,,,", "T,,www,,,,,,,,,,", "T,,,w,,,,l,,,,,T", "T,,,,,,,,,,,,,,T", "TT,,,,,,,,,,g,,T", "TTTTTTTTTTTTTTTT",
      "TTTTTTTTTTTTTTTT", "TTTTTTTTTTTTTTTT" },
    { "TTTTTTTTTTTTTTTT", "T,,T,,,,,,T,,,TT", "T,,,,T,,,,,,T,,T", "T,T,,,,TT,,,,,,T", "T,,,,,,,T,,,T,,T", "T,,T,,,,,,,,,,,T",
      ",,,,,,T,,,,T,,,,", ",,,,,,,,,,,,,,,,", "T,,T,,,,,,,T,,,T", "T,,,,T,,,,,,,c,T", "T,T,,,,,,T,,T,TT", "TTTTTT,,,TTTTTTT",
      "TTTTTT,,,TTTTTTT", "TTTTTT,,,TTTTTTT" },
    { "################", "################", "#..............#", "#..l.......b...#", "#..............#", "#...##....##...#",
      "....##....##...#", "...............#", "#..............#", "#..............#", "########D#######", "########.#######",
      "########.#######", "########.#######" },
    { "TTTTTTTTTTTTTTTT", "Twwwwwwwwwwwww,T", "Twwwwwwwwwwwww,T", "Twwww,,,,wwwww,T", "Twwww,,c,,wwww,T", "Tww,,,,,,,ww,,,T",
      "T,,,,,,,,,,,,,,,", "T,,,,,,,,,,,,,,,", "T,,wwww,,,,,,,,T", "Twwwwwww,,,,,wwT", "TwwwwwwwwwwwwwwT", "TTTTTTTTTTTTTTTT",
      "TTTTTTTTTTTTTTTT", "TTTTTTTTTTTTTTTT" },
    { "######...#######", "######...#######", "#..............#", "#...#......#...#", "#..............#", "#..............#",
      "......#..#.....#", "...............#", "#...#......#...#", "#..............#", "#..l....n......#", "################",
      "################", "################" },
    { "########.#######", "########.#######", "#..............#", "#..#........#..#", "#..............#", "#..#........#..#",
      "#..............#", "#......k.......#", "#..#........#..#", "#..............#", "#...l..........#", "################",
      "################", "################" },
};

enum op { SAY, ASK, IF, SET, GIVE, PAY, HEAL, SAVE, BATTLE, DRAW, STOP };

struct line {
    u8 op, to;
    u16 value;
    const char *text;
};

static const struct line elder[] = {
    { IF, 6, KING, 0 },
    { IF, 4, MET, 0 },
    { SAY, 0, 0, "ELDER: THE LANTERNS ARE\nGOING OUT, ONE BY ONE." },
    { SET, 0, MET, 0 },
    { SAY, 0, 0, "THE KING BELOW THE GATE\nEATS THEIR LIGHT." },
    { STOP, 0, 0, 0 },
    { SAY, 0, 0, "ELDER: LOOK, THEY BURN!" },
    { STOP, 0, 0, 0 },
};
static const struct line gardener[] = {
    { IF, 5, HERBS, 0 },
    { SAY, 0, 0, "TAKE SOME HERBS. THE\nCAVE IS NO PLACE TO\nBE WITHOUT." },
    { GIVE, 3, HERB, 0 },
    { SET, 0, HERBS, 0 },
    { STOP, 0, 0, 0 },
    { ASK, 9, 0, "A TONIC FOR 30 COINS?" },
    { PAY, 10, 30, 0 },
    { GIVE, 1, TONIC, 0 },
    { STOP, 0, 0, 0 },
    { SAY, 0, 0, "ANOTHER TIME." },
    { STOP, 0, 0, 0 },
};
static const struct line lantern[] = {
    { HEAL, 0, 0, 0 },
    { ASK, 4, 0, "THE LIGHT WARMS YOU.\nREST AND REMEMBER?" },
    { SAVE, 0, 0, 0 },
    { SAY, 0, 0, "YOUR WAY IS WRITTEN\nIN THE FLAME." },
    { STOP, 0, 0, 0 },
};
static const struct line sword[] = {
    { IF, 4, SWORD, 0 },
    { GIVE, 1, OLD_SWORD, 0 },
    { SET, 0, SWORD, 0 },
    { DRAW, 0, 0, 0 },
    { STOP, 0, 0, 0 },
};
static const struct line ring[] = {
    { IF, 5, RING, 0 },
    { GIVE, 1, EMBER_RING, 0 },
    { GIVE, 2, FLASK, 0 },
    { SET, 0, RING, 0 },
    { DRAW, 0, 0, 0 },
    { STOP, 0, 0, 0 },
};
static const struct line knight[] = {
    { IF, 7, KNIGHT, 0 },
    { SAY, 0, 0, "A HOLLOW KNIGHT BARS\nTHE WAY." },
    { BATTLE, 0, 2, 0 },
    { SET, 0, KNIGHT, 0 },
    { GIVE, 1, IRON_KEY, 0 },
    { SET, 0, KEY, 0 },
    { DRAW, 0, 0, 0 },
    { STOP, 0, 0, 0 },
};
static const struct line gate[] = {
    { IF, 3, KEY, 0 },
    { SAY, 0, 0, "LOCKED. SOMETHING BELOW\nBREATHES." },
    { STOP, 0, 0, 0 },
    { SAY, 0, 0, "THE IRON KEY TURNS." },
    { SET, 0, OPEN, 0 },
    { DRAW, 0, 0, 0 },
    { STOP, 0, 0, 0 },
};
static const struct line king[] = {
    { SAY, 0, 0, "SO MUCH LIGHT IN SUCH\nSMALL HANDS." },
    { BATTLE, 0, 3, 0 },
    { SET, 0, KING, 0 },
    { SAY, 0, 0, "THE LANTERNS TAKE FIRE\nALL OVER THE HOLD." },
    { STOP, 0, 0, 0 },
};
static const struct line barrel[] = {
    { IF, 4, COIN, 0 },
    { SAY, 0, 0, "SIXTY COINS UNDER A\nLOOSE STONE." },
    { SET, 0, COIN, 0 },
    { PAY, 0, (u16)-60, 0 },
    { STOP, 0, 0, 0 },
};

static const struct { char who; const struct line *lines; } scripts[] = {
    { 'f', elder }, { 'g', gardener }, { 'l', lantern }, { 'c', sword }, { 'C', ring }, { 'n', knight }, { 'D', gate }, { 'k', king }, { 'b', barrel },
};

static u16 map[32 * 28];

char cell(u8 room, s8 x, s8 y)
{
    char c;
    if (x < 0 || x >= ROOM_W || y < 0 || y >= ROOM_H) return '.';
    c = rooms[room][y][x];
    if (c == 'D' && (flags & OPEN)) return '.';
    if (c == 'n' && (flags & KNIGHT)) return '.';
    if (c == 'k' && (flags & KING)) return '.';
    if (c == 'c' && room == 3) return 'C';
    return c;
}

static u16 tile_for(char c)
{
    switch (c) {
    case '#': return T_WALL;
    case 'T': return T_TREE;
    case 'w': return T_WATER;
    case ',': case 'f': case 'g': return T_GRASS;
    case 'l': return T_LANTERN;
    case 'D': return T_DOOR;
    case 'c': return flags & SWORD ? T_OPENED : T_CHEST;
    case 'C': return flags & RING ? T_OPENED : T_CHEST;
    default: return T_FLOOR;
    }
}

/* With the screen off for a moment. */
void room_draw(void)
{
    u8 x, y;
    u16 *row = map;
    for (y = 0; y < ROOM_H; y++, row += 64)
        for (x = 0; x < ROOM_W; x++) {
            u16 t = 0x400 | tile_for(cell(place.room, x, y));
            u16 *p = row + x * 2;
            p[0] = t;
            p[1] = t + 1;
            p[32] = t + 2;
            p[33] = t + 3;
        }
    WaitForVBlank();
    dmaCopyVram((u8 *)map, VRAM_BG1, sizeof(map));
}

void give(u8 item, u8 n)
{
    bag[item] = MIN(bag[item] + n, 9);
    if (item == OLD_SWORD) party[0].weapon = 6;
    if (item == EMBER_RING) party[1].magic += 4;
}

static const struct line *line_now(void)
{
    return scripts[talk.script].lines + talk.line;
}

void say(u8 script)
{
    talk.script = script;
    talk.line = 0;
    talk.chars = 0;
    talk.wait = 0;
    talk.asking = 0;
    text_box(1, 19, 30, 8);
    mode_set(TALK);
}

/* Who stands at a place, as a number for say(), or 255. */
static u8 someone(s8 x, s8 y)
{
    char c = cell(place.room, x, y);
    u8 i;
    for (i = 0; i < COUNT(scripts); i++)
        if (scripts[i].who == c) return i;
    return 255;
}

/* Shows one more letter; whether that was the last. */
static u8 type(const char *text)
{
    u8 x = 3, y = 21, n = 0;
    const char *p;
    for (p = text; *p && n < talk.chars; p++, n++) {
        if (*p == '\n') {
            x = 3;
            y += 2;
        } else
            x++;
    }
    if (!*p) return 1;
    if (*p != '\n') {
        char s[2];
        s[0] = *p;
        s[1] = 0;
        text_at(x, y, 0, s);
    }
    talk.chars += pad & KEY_B ? 1 : 1;
    return 0;
}

static void next_line(u8 to)
{
    talk.line = to;
    talk.chars = 0;
    talk.wait = 0;
    text_box(1, 19, 30, 8);
}

void talk_tick(void)
{
    const struct line *l = line_now();
    u8 k;
    switch (l->op) {
    case SAY:
        if (type(l->text)) {
            if ((++talk.wait & 31) == 0) text_at(28, 25, 1, talk.wait & 32 ? "*" : " ");
            if (pressed & KEY_A) next_line(talk.line + 1);
        } else if (pressed & KEY_A)
            for (k = 0; k < 60 && !type(l->text); k++) {}
        break;
    case ASK:
        if (!type(l->text)) break;
        if (!talk.asking) {
            talk.asking = 1;
            talk.answer = 0;
        }
        if (pressed & (KEY_LEFT | KEY_RIGHT)) talk.answer ^= 1;
        text_format(18, 25, 1, "%cYES %cNO", talk.answer ? ' ' : '>', talk.answer ? '>' : ' ');
        if (pressed & KEY_A) {
            talk.asking = 0;
            next_line(talk.answer ? l->to : talk.line + 1);
        }
        break;
    case IF:
        talk.line = flags & l->value ? l->to : talk.line + 1;
        break;
    case SET:
        flags |= l->value;
        talk.line++;
        break;
    case GIVE:
        if (talk.wait == 0) {
            give(l->value, l->to);
            text_format(3, 21, 2, "GOT %s X%d", items[l->value].name, l->to);
        }
        if (++talk.wait > 20 && (pressed & KEY_A)) next_line(talk.line + 1);
        else if (talk.wait == 200) talk.wait = 100;
        break;
    case PAY:
        if ((s16)l->value > 0 && gold < l->value) talk.line = l->to - 1;
        else {
            gold -= (s16)l->value;
            talk.line++;
        }
        break;
    case HEAL:
        for (k = 0; k < 2; k++) {
            party[k].hp = party[k].hp_max;
            party[k].mp = party[k].mp_max;
            party[k].status = 0;
        }
        talk.line++;
        break;
    case SAVE:
        game_save();
        talk.line++;
        break;
    case BATTLE:
        talk.line++;
        fight_start(l->value);
        break;
    case DRAW:
        room_draw();
        talk.line++;
        break;
    default:
        text_clear();
        mode_set(flags & KING ? WON : WALK);
    }
}

/* Walking, a cell at a time. */
void walk_tick(void)
{
    static const s8 dx[4] = { 0, 0, -1, 1 }, dy[4] = { 1, -1, 0, 0 };
    s8 cx, cy;
    char c;
    if (place.left) {
        place.x += dx[place.dir] * 2;
        place.y += dy[place.dir] * 2;
        place.left -= 2;
        place.frame++;
        if (place.left) return;
        steps++;
        cx = place.x >> 4;
        cy = place.y >> 4;
        if (place.x < 0 || place.x >= 256 || place.y < 0 || place.y >= 224) {
            if (place.x < 0) { place.room--; place.x = 240; }
            else if (place.x >= 256) { place.room++; place.x = 0; }
            else if (place.y < 0) { place.room -= 3; place.y = 208; }
            else { place.room += 3; place.y = 0; }
            room_draw();
            return;
        }
        /* Worse in the dark. */
        if (place.room != 0 && steps > 12 && rnd_below(place.room >= 3 ? 14 : 22) == 0) {
            steps = 0;
            fight_start(place.room >= 3 ? rnd_below(2) : 0);
            return;
        }
        if (party[0].status & POISON && (steps & 3) == 0 && party[0].hp > 1) party[0].hp--;
    }
    if (pressed & KEY_X) {
        menu.cursor = menu.who = menu.top = 0;
        menu.open = 1;
        mode_set(MENU);
        return;
    }
    cx = (place.x >> 4) + dx[place.dir];
    cy = (place.y >> 4) + dy[place.dir];
    if (pressed & KEY_A) {
        u8 who = someone(cx, cy);
        if (who != 255) {
            say(who);
            return;
        }
    }
    if (pad & KEY_DOWN) place.dir = 0;
    else if (pad & KEY_UP) place.dir = 1;
    else if (pad & KEY_LEFT) place.dir = 2;
    else if (pad & KEY_RIGHT) place.dir = 3;
    else return;
    cx = (place.x >> 4) + dx[place.dir];
    cy = (place.y >> 4) + dy[place.dir];
    c = cell(place.room, cx, cy);
    if (c == '.' || c == ',') place.left = 16;
}
