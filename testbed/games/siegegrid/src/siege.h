#ifndef SIEGE_H
#define SIEGE_H
#include "kit/kit.h"
#include "art.h"

#define W 16
#define H 12
#define CELLS (W * H)
#define UNITS 12
#define CELL(x, y) ((u8)((y) << 4 | (x)))
#define NOWHERE 255
#define FAR 0x7f

enum ground { PLAIN, WOOD, LAKE, STONE, PATH, HILLS };
enum kind { SWORDSMAN, ARCHER, KNIGHT, MAGE, KINDS };
enum phase { TITLE, CHOOSE, GO, STRIKE, ENEMY, SHOW, OVER };

struct unit {
    s16 x, y;          /* pixels, on the way to the cell */
    s8 hp;
    u8 kind, team, cell;
    u8 done, shake;
    u8 level, kills;
};

struct kind_info {
    const char *name;
    s8 hp, power, guard, steps;
    u8 near, far, tile;
    s8 (*blow)(const struct unit *from, const struct unit *to);
};

enum event_type { NONE, MOVE, HIT, HEAL, CRY };
struct event {
    u8 type, who;
    union {
        struct { u8 path[6]; } move;
        struct { u8 whom; s8 loss; u8 kills; } hit;
        struct { s16 amount; } heal;
        u8 raw[6];
    } u;
};

struct queue { struct event of[8]; u8 head, count, step, timer; };

struct game {
    u16 time;
    u16 turn;
    u8 phase, cursor, chosen, target;
    u8 from, team, level, winner;
    u8 thinking, options, shown, map;
};

struct option { s16 value; u8 cell, target; };

struct plan {
    struct option best;
    u16 looked, cut;
};

extern struct unit units[UNITS];
extern u8 terrain[CELLS];
extern struct queue events;
extern struct game game;
extern u8 costs[CELLS];
extern struct plan plan;
extern const struct kind_info kinds[KINDS];

/* rules.c */
void war_start(void);
u8 unit_at(u8 cell);
s8 strike(u8 who, u8 whom);
void unit_tick(u8 i);     /* called by all_units, which is in assembly */
u8 alive(u8 team);
/* paths.c */
void reach(u8 who);
u8 can_stop(u8 who, u8 cell);
u8 path_to(u8 cell, u8 *path, u8 most);
void sort(void *base, u16 n, u16 size, s16 (*order)(const void *, const void *));
/* think.c */
void think(u8 who);
/* events.c */
struct event *event_new(u8 type, u8 who);
u8 events_tick(void);
/* near.asm */
#ifdef HOST
#define cells_apart(a, b) host_apart(a, b)
#define all_units() host_units()
u16 host_apart(u8 a, u8 b);
void host_units(void);
#else
u16 cells_apart(u8 a, u8 b);
void all_units(void);     /* unit_tick for each */
#endif
#endif
