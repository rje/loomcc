/* The other army: what to do with a unit, and what the answer may be. */
#include "siege.h"

struct plan plan;

static struct option options[40];

static s16 by_value(const void *a, const void *b)
{
    const struct option *x = a, *y = b;
    /* The best first. */
    if (x->value != y->value) return x->value > y->value ? -1 : 1;
    return (s16)x->cell - (s16)y->cell;
}

static s16 worth(const struct unit *u)
{
    return u->hp <= 0 ? 0 : u->hp * 4 + 30 + u->level * 5;
}

static s16 balance(u8 team)
{
    s16 v = 0;
    u8 i;
    for (i = 0; i < UNITS; i++) v += units[i].team == team ? worth(&units[i]) : -worth(&units[i]);
    return v;
}

/* What `team` can make of it by blows alone, `depth` of them, each side in
   turn; between low and high. */
static s16 blows(u8 team, u8 depth, s16 low, s16 high)
{
    u8 i, j;
    s16 best = balance(team);
    if (!depth) return best;
    if (best > low) low = best;
    for (i = 0; i < UNITS && low < high; i++) {
        const struct kind_info *k = &kinds[units[i].kind];
        if (units[i].hp <= 0 || units[i].team != team) continue;
        for (j = 0; j < UNITS; j++) {
            s8 was = units[j].hp;
            u16 far;
            s16 v;
            if (was <= 0 || units[j].team == team) continue;
            far = cells_apart(units[i].cell, units[j].cell);
            if (far > (u16)(k->far + (depth > 1 ? 0 : k->steps - 2)) || far < k->near) continue;
            units[j].hp -= strike(i, j);
            v = -blows(!team, depth - 1, -high, -low);
            units[j].hp = was;
            plan.looked++;
            if (v > best) best = v;
            if (v > low) low = v;
            if (low >= high) {
                plan.cut++;
                goto enough;
            }
        }
    }
enough:
    return best;
}

/* The nearest foe over the ground, not through it. */
static u8 nearest(u8 who)
{
    u8 i, best = NOWHERE;
    u16 least = 0xffff;
    for (i = 0; i < UNITS; i++) {
        u16 d;
        if (units[i].hp <= 0 || units[i].team == units[who].team) continue;
        d = cells_apart(units[who].cell, units[i].cell) * 8 + units[i].hp;
        if (d < least) least = d, best = i;
    }
    return best;
}

void think(u8 who)
{
    struct unit *u = &units[who];
    const struct kind_info *k = &kinds[u->kind];
    u8 home = u->cell, i, c, n = 0, foe = nearest(who);
    reach(who);
    /* Each cell, first by a rough value: blows from there, cover, closeness. */
    for (c = 0; c < CELLS; c++) {
        struct option o = { -999, 0, NOWHERE };
        if (!can_stop(who, c)) continue;
        o.cell = c;
        o.value = (terrain[c] == WOOD) * 3 + (terrain[c] == HILLS) * 5 - (foe == NOWHERE ? 0 : (s16)cells_apart(c, units[foe].cell) * 6);
        u->cell = c;
        for (i = 0; i < UNITS; i++) {
            u16 d;
            s16 v;
            if (units[i].hp <= 0 || units[i].team == u->team) continue;
            d = cells_apart(c, units[i].cell);
            if (d < k->near || d > k->far) continue;
            v = strike(who, i) * 9;
            if (v >= units[i].hp * 9) v += 200;
            if (o.target == NOWHERE || v > o.value) o.value = v + (o.target == NOWHERE ? 40 : 0), o.target = i;
        }
        u->cell = home;
        if (n < COUNT(options)) options[n++] = o;
        else if (o.value > options[n - 1].value) options[n - 1] = o;
    }
    sort(options, n, sizeof options[0], by_value);
    game.options = n;
    /* The first few with what may come back. */
    plan.best = options[0];
    plan.best.value = -32000;
    for (i = 0; i < n && i < 2 + game.level; i++) {
        s8 was = 0;
        s16 v;
        u->cell = options[i].cell;
        if (options[i].target != NOWHERE) {
            was = units[options[i].target].hp;
            units[options[i].target].hp -= strike(who, options[i].target);
        }
        v = options[i].value - blows(!u->team, 1 + (game.level > 1), -32000, 32000);
        if (options[i].target != NOWHERE) units[options[i].target].hp = was;
        if (v > plan.best.value) {
            plan.best = options[i];
            plan.best.value = v;
        }
    }
    u->cell = home;
}
