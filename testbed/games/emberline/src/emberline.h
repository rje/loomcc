#ifndef EMBERLINE_H
#define EMBERLINE_H
#include "kit/kit.h"
#include "art.h"

#define FOES 14
#define SHOTS 24
#define EMBERS 40
#define FP 4 /* 12.4 fixed point */

enum phase { INTRO, FIGHT, PAUSED, LOST, WON };
enum foe_kind { GONE, MOTH, DART, ORB, WASP, POD, FOE_KINDS };

struct ship {
    s16 x, y;
    u8 power, shield;
    u8 cool, safe;
    u8 lives, bombs;
    s8 tilt;
    u8 shots_live;
};

/* What a foe does with its bytes depends on its kind. */
union memory {
    struct { u8 angle, radius; s16 centre; } orbit;
    struct { s16 vx, vy; } dive;
    struct { u8 wait, burst; u8 aim, spare; } gun;
};

struct foe {
    s16 x, y;
    union memory m;
    u16 age;
    u8 kind, hp;
    u8 flash, carries;
};

struct boss {
    s16 x, y;
    s16 hp;
    u16 age;
    u8 stage, on;
    u8 spin, flash;
};

struct drop { s16 x, y; u8 kind, on; };

struct flags {
    u16 bombing : 5;
    u16 shake : 3;
    u16 warned : 1;
    u16 level : 4;
    u16 beaten : 3;
};

struct waves {
    u16 at, wait;
    u8 loops, depth;
    u16 back;
    u16 kills;
};

extern struct ship ship;
extern struct foe foes[FOES];
extern struct boss boss;
extern struct drop drops[4];
extern struct flags field;
extern struct waves waves;
extern s16 shot_x[SHOTS], shot_y[SHOTS];
extern u8 shot_kind[SHOTS];
extern s16 ember_x[EMBERS], ember_y[EMBERS];
extern s8 ember_vx[EMBERS], ember_vy[EMBERS];
extern u8 ember_life[EMBERS];
extern struct fire { s16 x, y; u8 age, big; } fires[12];
extern u32 points, best;
extern u8 phase;

void ship_start(void);
void ship_tick(void);
void ship_hit(void);
void shots_tick(void);
void ember_add(s16 x, s16 y, u8 angle, u8 speed);
void ember_fan(s16 x, s16 y, u8 angle, u8 n, u8 step, u8 speed);
void embers_tick(void);
void fire_add(s16 x, s16 y, u8 big);
void fires_tick(void);
void drop_add(s16 x, s16 y);
void drops_tick(void);

void waves_start(void);
void waves_tick(void);
void foes_clear(void);
void foes_tick(void);
void foe_damage(struct foe *f, u8 n);
u8 aim_at_ship(s16 x, s16 y);
void boss_tick(void);
void award(u16 n);
void draw(void);
#endif
