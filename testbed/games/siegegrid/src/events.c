/* What happened, to be shown one after the other. */
#include "siege.h"

struct queue events;

struct event *event_new(u8 type, u8 who)
{
    static struct event spare;
    struct event *e = &spare;
    u8 i;
    if (events.count < COUNT(events.of)) e = &events.of[(events.head + events.count++) & 7];
    e->type = type;
    e->who = who;
    for (i = 0; i < sizeof e->u.raw; i++) e->u.raw[i] = NOWHERE;
    return e;
}

static void line(const char *text, u8 who, s16 n)
{
    text_at(1, 25, 0, "                              ");
    text_format(1, 25, units[who].team ? 3 : 1, text, kinds[units[who].kind].name, n);
}

/* Shows the first event a little more; whether any is left. */
u8 events_tick(void)
{
    struct event *e = &events.of[events.head];
    struct unit *u;
    u8 over = 0;
    if (!events.count) return 0;
    u = &units[e->who];
    events.timer++;
    switch (e->type) {
    case MOVE:
        if (events.timer < 5) break;
        events.timer = 0;
        if (events.step < sizeof e->u.move.path && e->u.move.path[events.step] != NOWHERE) u->cell = e->u.move.path[events.step++];
        else over = 1;
        break;
    case HIT: {
        struct unit *v = &units[e->u.hit.whom];
        if (events.timer == 1) {
            v->hp -= e->u.hit.loss;
            if (v->hp < 0) v->hp = 0;
            v->shake = 16;
            line("%s HITS FOR %d", e->who, e->u.hit.loss);
            if (v->hp == 0) {
                u->kills++;
                if (u->level < 9) u->level++;
                e->u.hit.kills = 1;
            }
        }
        over = events.timer > 24;
        break;
    }
    case HEAL:
        if (events.timer == 1) {
            s16 hp = u->hp + e->u.heal.amount;
            u->hp = (s8)MIN(hp, kinds[u->kind].hp);
            line("%s RESTS, HP %d", e->who, u->hp);
        }
        over = events.timer > 16;
        break;
    case CRY:
        if (events.timer == 1) {
            text_at(1, 25, 0, "                              ");
            text_format(1, 25, 2, "%s TURN %u", e->who < 6 ? "YOUR" : "THEIR", game.turn);
        }
        /* fallthrough */
    default:
        over = events.timer > 30;
    }
    if (over) {
        events.timer = events.step = 0;
        events.head = (events.head + 1) & 7;
        events.count--;
    }
    return 1;
}
