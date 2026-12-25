/* Turns: everyone chooses, then the fastest goes first. */
#include "lanternhold.h"

struct hero party[2];
struct foe foe;
struct fight fight;

const char *const hero_names[2] = { "MARA", "TOBIN" };

enum { CHOOSING, ACTING, TELLING, ENDING };
enum { STRIKE, SPARK, DEFEND, USE, FLEE, COMMANDS };
static const char *const commands[COMMANDS] = { "STRIKE", "SPARK", "GUARD", "ITEM", "FLEE" };

static const struct kind {
    const char *name;
    s16 hp;
    u8 power, armour, speed, tile;
    u16 xp, gold;
    const char *moves; /* one letter for each thing it does, in turn */
} kinds[4] = {
    { "SLIME", 18, 9, 3, 4, S_SLIME, 14, 9, "phh" },
    { "WISP", 26, 12, 5, 11, S_WISP, 26, 16, "bwhh" },
    { "KNIGHT", 80, 13, 10, 7, S_KNIGHT, 120, 60, "gbhhh" },
    { "KING", 120, 13, 10, 9, S_KING, 500, 0, "bwghhb" },
};

u32 xp_for(u8 level)
{
    return (u32)level * level * level * 4 + 12;
}

void hero_start(struct hero *h, u8 who)
{
    static const struct hero start[2] = {
        { 0, 34, 34, 6, 6, 1, 10, 6, 8, 4, 0, 0, 0 },
        { 0, 26, 26, 16, 16, 1, 7, 4, 9, 9, 0, 0, 0 },
    };
    *h = start[who];
}

/* More experience; how many levels it was worth. */
u8 hero_learn(struct hero *h, u32 xp)
{
    u8 n = 0;
    h->xp += xp;
    while (h->level < 30 && h->xp >= xp_for(h->level)) {
        h->xp -= xp_for(h->level);
        h->level++;
        h->hp_max += 5 + h->level / 2 + rnd_below(3);
        h->mp_max += 2 + (h->magic >> 2);
        h->hp = h->hp_max;
        h->power += 2;
        h->armour += h->level & 1 ? 1 : 2;
        h->magic += 1 + (rnd() & 1);
        n++;
    }
    return n;
}

static s16 damage(u16 power, u16 armour)
{
    s32 d = (s32)power * power * 3 / (power + armour * 2);
    d = d * (90 + rnd_below(21)) / 100;
    return d < 1 ? 1 : (s16)d;
}

void party_line(void)
{
    u8 i;
    for (i = 0; i < 2; i++) {
        const struct hero *h = &party[i];
        u8 pal = h->hp <= 0 ? 3 : h->status & POISON ? 2 : 0;
        text_format(2 + i * 15, 25, pal, "%s %d/%d ", hero_names[i], h->hp, h->hp_max);
        text_format(2 + i * 15, 26, pal, "L%d M%d ", h->level, h->mp);
    }
}

void fight_start(u8 kind)
{
    const struct kind *k = &kinds[kind];
    foe.kind = kind;
    foe.hp = foe.hp_max = k->hp + (kind < 2 ? party[0].level * 4 : 0);
    foe.status = foe.rage = 0;
    fight.stage = CHOOSING;
    fight.turn = party[0].hp > 0 ? 0 : 1;
    fight.cursor = fight.count = fight.at = 0;
    fight.picking = 0;
    fight.rounds = 0;
    fight.boss = kind >= 2;
    text_clear();
    text_box(0, 18, 32, 10);
    text_format(4, 3, 1, "%s", k->name);
    party_line();
    mode_set(FIGHT);
}

static void tell(const char *fmt, const char *who, s16 n)
{
    text_at(2, 20, 0, "                            ");
    text_format(2, 20, 1, fmt, who, n);
    fight.stage = TELLING;
    fight.timer = 0;
}

static void queue(u8 who, u8 what, u8 with, u8 speed)
{
    /* Kept in order, the fastest first. */
    u8 i = fight.count++;
    while (i && fight.acts[i - 1].speed < speed) {
        fight.acts[i] = fight.acts[i - 1];
        i--;
    }
    fight.acts[i].who = who;
    fight.acts[i].what = what;
    fight.acts[i].with = with;
    fight.acts[i].speed = speed;
}

static u8 next_item(u8 from, s8 step)
{
    u8 i = from, k;
    for (k = 0; k < ITEMS; k++) {
        i = (u8)(i + step + ITEMS) % ITEMS;
        if (bag[i] && items[i].use) return i;
    }
    return 0;
}

static void choose(void)
{
    u8 i, done = 0;
    if (fight.turn < 2 && party[fight.turn].hp > 0) {
        if (fight.picking) {
            if (kit_repeat(KEY_DOWN)) fight.item_at = next_item(fight.item_at, 1);
            if (kit_repeat(KEY_UP)) fight.item_at = next_item(fight.item_at, -1);
            text_format(16, 21, 1, "%s X%d   ", items[fight.item_at].name, bag[fight.item_at]);
            if (pressed & KEY_B) fight.picking = 0;
            if (pressed & KEY_A) {
                queue(fight.turn, USE, fight.item_at, party[fight.turn].speed + 20);
                fight.picking = 0;
                done = 1;
            }
        } else {
            if (kit_repeat(KEY_DOWN)) fight.cursor = (fight.cursor + 1) % COMMANDS;
            if (kit_repeat(KEY_UP)) fight.cursor = fight.cursor ? fight.cursor - 1 : COMMANDS - 1;
            if (fight.shown != fight.cursor + fight.turn * 8 + 1) {
                fight.shown = fight.cursor + fight.turn * 8 + 1;
                for (i = 0; i < COMMANDS; i++)
                    text_format(2 + (i / 3) * 9, 21 + i % 3, i == fight.cursor ? 1 : 0, "%c%s ", i == fight.cursor ? '>' : ' ', commands[i]);
                text_format(2, 19, 2, "%s?   ", hero_names[fight.turn]);
            }
            if (pressed & KEY_A) {
                if (fight.cursor == USE) {
                    fight.item_at = next_item(ITEMS - 1, 1);
                    if (fight.item_at) fight.picking = 1;
                } else if (fight.cursor != SPARK || party[fight.turn].mp >= 4) {
                    queue(fight.turn, fight.cursor, 0, party[fight.turn].speed + (fight.cursor == DEFEND ? 30 : (rnd() & 3)));
                    done = 1;
                }
            }
        }
        if (!done) return;
    }
    if (++fight.turn >= 2) {
        queue(2, 0, 0, kinds[foe.kind].speed + (rnd() & 3));
        fight.at = 0;
        fight.stage = ACTING;
        for (i = 19; i < 25; i++) text_at(1, i, 0, "                              ");
    }
    fight.shown = 0;
}

static void foe_acts(void)
{
    const struct kind *k = &kinds[foe.kind];
    const char *m = k->moves;
    struct hero *h;
    u8 who, n = 0;
    s16 d;
    while (m[n]) n++;
    who = party[0].hp <= 0 || (party[1].hp > 0 && (rnd() & 3) == 0) ? 1 : 0;
    h = &party[who];
    foe.status &= ~GUARD;
    switch (m[fight.rounds % n]) {
    case 'p':
        h->status |= POISON;
        tell("%s IS POISONED", hero_names[who], 0);
        return;
    case 'b': /* burns both */
        for (n = 0; n < 2; n++)
            if (party[n].hp > 0) {
                d = damage(k->power, party[n].magic + party[n].armour) / 2 + 1;
                party[n].hp = MAX(0, party[n].hp - d);
            }
        tell("%s BREATHES FIRE", k->name, 0);
        break;
    case 'w':
        h->status |= WEAK;
        tell("%s FEELS WEAK", hero_names[who], 0);
        break;
    case 'g':
        foe.status |= GUARD;
        foe.rage++;
        tell("%s GATHERS ITSELF", k->name, 0);
        break;
    default:
        d = damage(k->power + foe.rage * 3, h->armour);
        if (h->status & GUARD) d = (d + 1) >> 1;
        h->hp = MAX(0, h->hp - d);
        tell("%s LOSES %d", hero_names[who], d);
    }
    party_line();
}

static void hero_acts(const struct act *a)
{
    struct hero *h = &party[a->who];
    const struct kind *k = &kinds[foe.kind];
    s16 d;
    if (h->hp <= 0) {
        fight.stage = ACTING;
        return;
    }
    if (a->what != DEFEND) h->status &= ~GUARD;
    switch (a->what) {
    case STRIKE:
        d = damage(h->power + h->weapon, k->armour);
        if (h->status & WEAK) d -= d / 3;
        if (foe.status & GUARD) d /= 2;
        if (rnd_below(16) == 0) d *= 2;
        foe.hp -= d;
        tell("%s HITS FOR %d", hero_names[a->who], d);
        break;
    case SPARK:
        h->mp -= 4;
        d = damage(h->magic * 2 + 4, k->armour >> 1);
        foe.hp -= d;
        tell("%s BURNS IT FOR %d", hero_names[a->who], d);
        break;
    case DEFEND:
        h->status |= GUARD;
        tell("%s STANDS FIRM", hero_names[a->who], 0);
        break;
    case USE:
        if (bag[a->with] && items[a->with].use(h)) bag[a->with]--;
        tell("%s TAKES IT", hero_names[a->who], 0);
        break;
    case FLEE:
        if (!fight.boss && rnd_below(3)) {
            tell("%s: THIS WAY!", hero_names[a->who], 0);
            fight.stage = ENDING;
            fight.timer = 0;
            foe.hp = 0;
            foe.kind = 255;
        } else
            tell("NO WAY OUT, %s", hero_names[a->who], 0);
    }
    party_line();
}

static void spoils(void)
{
    const struct kind *k = &kinds[foe.kind];
    u8 i;
    gold += k->gold + (rnd_below(5) * (u32)k->gold) / 10;
    if (gold > 999999UL) gold = 999999UL;
    text_format(2, 20, 1, "%s FALLS. %d XP          ", k->name, k->xp);
    for (i = 0; i < 2; i++) {
        party[i].status &= POISON;
        if (party[i].hp > 0 && hero_learn(&party[i], k->xp)) text_format(2, 22 + i, 2, "%s IS NOW LEVEL %d", hero_names[i], party[i].level);
        if (party[i].hp <= 0) party[i].hp = 1;
    }
    party_line();
}

void fight_tick(void)
{
    switch (fight.stage) {
    case CHOOSING:
        choose();
        break;
    case ACTING:
        if (party[0].hp <= 0 && party[1].hp <= 0) {
            text_clear();
            mode_set(LOST);
            break;
        }
        if (foe.hp <= 0) {
            spoils();
            fight.stage = ENDING;
            fight.timer = 0;
            break;
        }
        if (fight.at == fight.count) {
            fight.count = fight.at = 0;
            fight.rounds++;
            fight.turn = 0;
            fight.cursor = 0;
            fight.stage = CHOOSING;
            break;
        }
        if (fight.acts[fight.at].who == 2) foe_acts();
        else hero_acts(&fight.acts[fight.at]);
        fight.at++;
        break;
    case TELLING:
        if (++fight.timer > 36 || (fight.timer > 6 && (pressed & KEY_A))) fight.stage = ACTING;
        break;
    case ENDING:
        if (++fight.timer > 30 && ((pressed & KEY_A) || foe.kind == 255)) {
            text_clear();
            if (fight.boss) {
                text_box(1, 19, 30, 8);
                talk.chars = talk.wait = 0;
                mode_set(TALK);
            } else
                mode_set(WALK);
        }
        break;
    }
}

void fight_draw(void)
{
    s16 x = 120, y = 60;
    if (foe.kind == 255) return;
    if (fight.stage == TELLING && (fight.timer & 4)) x += 2;
    if (foe.hp > 0 || (fight.timer & 2)) {
        u8 i;
        s16 bar = (s16)((s32)MAX(foe.hp, 0) * 64 / foe.hp_max);
        sprite(x, y + (sine((u8)(game_tick * 2)) >> 7), kinds[foe.kind].tile, ATTR(1, 3), 1);
        for (i = 0; i < 8 && i * 8 < bar; i++) sprite(96 + i * 8, 84, S_HAND, ATTR(0, 3), 0);
    }
}
