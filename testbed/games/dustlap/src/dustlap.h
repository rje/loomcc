#ifndef DUSTLAP_H
#define DUSTLAP_H
#include "kit/kit.h"
#include "art.h"

#define CARS 4
#define POINTS 14
#define LAPS 2
#define MAP 128 /* tiles of 8 pixels each way */

typedef s32 fixed; /* 24.8 */
#define FIX(v) ((fixed)(v) << 8)

/* x >> n. (816-tcc has the wrong sign for 32 bits and n of 1 or 2.) */
#define SHIFT(x, n) ((x) < 0 ? (s32)~(~(u32)(x) >> (n)) : (s32)((u32)(x) >> (n)))

struct vec { fixed x, y; };

enum ground { GRASS, GRASS2, SAND, ROAD, KERB, LINE, BOOST, WATER };
enum stage { MENU, COUNTDOWN, RACING, FINISHED };

struct car {
    struct vec at;
    u32 time, best;      /* in ticks */
    u32 lap_start;
    s16 vx, vy;          /* 8.8, a tick */
    s16 speed;           /* along the heading */
    u16 heading;         /* 8.8 of a turn's 256 */
    s16 steer;
    u16 progress;        /* points passed since the start */
    u8 point, lap;
    u8 on, boost;
    u8 spin, driver;
    u8 done, place;
};

struct rules { /* of each ground */
    s16 top;             /* speed */
    u8 grip, drag;       /* how much of the sideways and forward speed goes */
};

struct view {
    struct vec at;
    s16 a, b, c, d;
    u16 scale;
    u8 angle, spare;
};

struct race {
    u32 clock;
    u16 off;             /* ticks away from the road */
    u8 stage, timer;
    u8 track, winner;
};

extern struct car cars[CARS];
extern u8 order[CARS];
extern struct view view;
extern struct race race;
extern u8 marks[8];      /* smoke */
extern u8 ground[MAP][MAP];
extern struct vec points[POINTS];

fixed fmul(fixed a, fixed b);
fixed distance(struct vec a, struct vec b);
struct vec vec_sub(struct vec a, struct vec b);
u8 heading_to(struct vec from, struct vec to);

void track_make(u8 which);
u8 ground_at(const struct vec *v);
void car_start(u8 i);
void car_tick(struct car *c, u16 keys);
void cars_meet(void);
u16 driver_keys(struct car *c);
void places(void);
void view_follow(const struct car *c);
#endif
