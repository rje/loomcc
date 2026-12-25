#include "dustlap.h"

struct car cars[CARS];
u8 order[CARS];

static const struct rules rules[8] = {
    [GRASS] = { 330, 40, 12 }, [GRASS2] = { 330, 40, 12 }, [SAND] = { 420, 24, 9 }, [ROAD] = { 800, 56, 3 },
    [KERB] = { 760, 48, 4 },   [LINE] = { 800, 56, 3 },    [BOOST] = { 1000, 60, 0 }, [WATER] = { 160, 90, 30 },
};

static const struct { s8 width; u8 look, nerve, push; } drivers[CARS] = { { 0, 0, 0, 13 }, { 10, 1, 24, 13 }, { -14, 1, 30, 12 }, { 4, 0, 36, 12 } };

void car_start(u8 i)
{
    static const struct car none;
    struct car *c = &cars[i];
    *c = none;
    c->at.x = points[0].x - FIX(24 + i * 14);
    c->at.y = points[0].y + (i & 1 ? FIX(14) : -FIX(14));
    c->heading = 0;
    c->point = 1;
    c->driver = i;
    c->best = 0xffffffffUL;
    order[i] = i;
}

static void passed(struct car *c)
{
    c->progress++;
    if (++c->point == POINTS) c->point = 0;
    if (c->point == 1) {
        u32 t = c->time - c->lap_start;
        if (c->lap && t < c->best) c->best = t;
        c->lap_start = c->time;
        if (c->lap++ == LAPS) c->done = 1;
    }
}

/* What the ground and the pedals do to the speed. (With the rest of car_tick
   this has more than the 255 bytes of locals that 816-tcc can reach.) */
static void roll(struct car *c, u16 keys, s16 push)
{
    const struct rules *r = &rules[c->on];
    u8 h = c->heading >> 8;
    s16 cs = cosine(h), sn = sine(h);
    s32 along, across;

    /* Into the car's own directions and back. */
    along = ((s32)c->vx * cs + (s32)c->vy * sn) >> 8;
    across = ((s32)c->vy * cs - (s32)c->vx * sn) >> 8;
    if (keys & KEY_B) along += push;
    if (keys & (KEY_Y | KEY_A)) along -= along > 0 ? 22 : 6;
    along -= along * r->drag >> 9;
    if (along > r->top) along -= (along - r->top) >> 3;
    if (along < -200) along = -200;
    across -= across * (keys & (KEY_L | KEY_R) ? r->grip >> 1 : r->grip) >> 8;
    c->speed = (s16)along;
    c->vx = (s16)((along * cs - across * sn) >> 8);
    c->vy = (s16)((along * sn + across * cs) >> 8);
}

void car_tick(struct car *c, u16 keys)
{
    s16 push = drivers[c->driver].push;

    c->on = ground_at(&c->at);
    if (c->on == BOOST && !c->boost) c->boost = 40;
    if (c->boost) {
        c->boost--;
        push += 20;
    }
    if (c->on == WATER && c->speed > 300 && !c->spin) c->spin = 30;
    if (c->spin) {
        c->spin--;
        keys = 0;
        c->heading += 0x700;
    }
    roll(c, keys, push);

    if (keys & KEY_LEFT) c->steer -= 40;
    else if (keys & KEY_RIGHT) c->steer += 40;
    else c->steer -= c->steer / 3;
    c->steer = c->steer > 420 ? 420 : c->steer < -420 ? -420 : c->steer;
    c->heading += (s16)((s32)c->steer * MIN(ABS(c->speed), 400) / 400);

    c->at.x += c->vx;
    c->at.y += c->vy;
    if (c->at.x < FIX(16) || c->at.x > FIX(1008)) { c->vx = -c->vx; c->at.x += c->vx * 2; }
    if (c->at.y < FIX(16) || c->at.y > FIX(1008)) { c->vy = -c->vy; c->at.y += c->vy * 2; }
    if (!c->done) c->time++;
    if (distance(c->at, points[c->point]) < FIX(60)) passed(c);
}

/* Cars that touch push each other away and share their speed. */
void cars_meet(void)
{
    u8 i, j;
    for (i = 0; i < CARS; i++)
        for (j = i + 1; j < CARS; j++) {
            struct car *a = &cars[i], *b = &cars[j];
            struct vec d = vec_sub(b->at, a->at);
            fixed gap, nx, ny, hit;
            if (ABS(d.x) > FIX(14) || ABS(d.y) > FIX(14)) continue;
            gap = distance(a->at, b->at);
            if (gap >= FIX(14)) continue;
            if (gap < FIX(1)) gap = FIX(1);
            nx = (d.x << 8) / gap;
            ny = (d.y << 8) / gap;
            hit = fmul(b->vx - a->vx, nx) + fmul(b->vy - a->vy, ny);
            if (hit < 0) {
                a->vx += (s16)fmul(hit, nx);
                a->vy += (s16)fmul(hit, ny);
                b->vx -= (s16)fmul(hit, nx);
                b->vy -= (s16)fmul(hit, ny);
            }
            gap = (FIX(14) - gap) >> 1;
            a->at.x -= fmul(gap, nx);
            a->at.y -= fmul(gap, ny);
            b->at.x += fmul(gap, nx);
            b->at.y += fmul(gap, ny);
        }
}

u16 driver_keys(struct car *c)
{
    struct vec to = points[c->point];
    u16 keys = KEY_B;
    s8 turn;
    u8 next = c->point + drivers[c->driver].look;
    if (next >= POINTS) next -= POINTS;
    if (drivers[c->driver].look && distance(c->at, to) < FIX(110)) {
        to.x = (to.x + points[next].x) >> 1;
        to.y = (to.y + points[next].y) >> 1;
    }
    to.x += FIX(drivers[c->driver].width);
    turn = (s8)(heading_to(c->at, to) - (u8)(c->heading >> 8));
    if (turn > 3) keys |= KEY_RIGHT;
    else if (turn < -3) keys |= KEY_LEFT;
    if (ABS(turn) > drivers[c->driver].nerve && c->speed > 380) keys = (keys & ~KEY_B) | KEY_Y;
    return keys;
}

static u32 standing(const struct car *c)
{
    fixed left = distance(c->at, points[c->point]);
    return ((u32)c->progress << 16) + (0xffff - (u16)(left >> 8)) + (c->done ? 0x40000000UL - (c->time << 8) : 0);
}

void places(void)
{
    u32 key[CARS];
    u8 i, j;
    for (i = 0; i < CARS; i++) key[i] = standing(&cars[i]);
    for (i = 1; i < CARS; i++) {
        u8 who = order[i];
        for (j = i; j && key[order[j - 1]] < key[who]; j--) order[j] = order[j - 1];
        order[j] = who;
    }
    for (i = 0; i < CARS; i++) cars[order[i]].place = i;
}
