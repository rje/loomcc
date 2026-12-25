/* Dustlap: a race on a map that turns. */
#include "dustlap.h"

struct view view;
struct race race;
u8 marks[8];

static struct { struct vec at; } smoke[8];
static u8 smoke_next;

/* Forward is up on the screen. */
void view_follow(const struct car *c)
{
    s16 cs, sn, turn;
    struct vec ahead;
    u16 want = 230 + ABS(c->speed) / 6;
    view.scale += (s16)(want - view.scale) >> 3;
    turn = (s8)((u8)(c->heading >> 8) - view.angle); /* / 4, which 816-opt breaks after a cast */
    if (turn < 0) view.angle -= (u16)-turn >> 2;
    else view.angle += (u16)turn >> 2;
    ahead.x = c->at.x + c->vx * 12;
    ahead.y = c->at.y + c->vy * 12;
    ahead = vec_sub(ahead, view.at);
    view.at.x += SHIFT(ahead.x, 2);
    view.at.y += SHIFT(ahead.y, 2);
    cs = cosine(view.angle);
    sn = sine(view.angle);
    view.a = (s16)(-(s32)sn * view.scale >> 8);
    view.b = (s16)(-(s32)cs * view.scale >> 8);
    view.c = (s16)((s32)cs * view.scale >> 8);
    view.d = (s16)(-(s32)sn * view.scale >> 8);
}

#define TWICE(reg, v) (reg = (u8)(v), reg = (u8)((u16)(v) >> 8))

static void view_show(void)
{
    s16 x = (s16)(view.at.x >> 8), y = (s16)(view.at.y >> 8);
    TWICE(REG_M7A, view.a);
    TWICE(REG_M7B, view.b);
    TWICE(REG_M7C, view.c);
    TWICE(REG_M7D, view.d);
    TWICE(REG_M7X, x);
    TWICE(REG_M7Y, y);
    TWICE(REG_M7HOFS, x - 128);
    TWICE(REG_M7VOFS, y - 112);
}

/* Where on the screen something is; whether it can be seen. */
static u8 seen(const struct vec *v, s16 *sx, s16 *sy)
{
    struct vec d = vec_sub(*v, view.at);
    s16 x, y, cs, sn;
    if (ABS(d.x) > FIX(240) || ABS(d.y) > FIX(240)) return 0;
    x = (s16)(d.x >> 8);
    y = (s16)(d.y >> 8);
    cs = cosine(view.angle);
    sn = sine(view.angle);
    *sx = 128 + (s16)(((s32)y * cs - (s32)x * sn) / (s16)view.scale);
    *sy = 112 - (s16)(((s32)x * cs + (s32)y * sn) / (s16)view.scale);
    return *sx > -16 && *sx < 264 && *sy > -16 && *sy < 232;
}

static void draw(void)
{
    static const struct { u8 tile, flip; } look[8] = {
        { S_CAR_UP, 0 },     { S_CAR_DIAG, 0 },      { S_CAR_SIDE, 0 },      { S_CAR_DIAG, FLIP_Y },
        { S_CAR_UP, FLIP_Y }, { S_CAR_DIAG, FLIP_X | FLIP_Y }, { S_CAR_SIDE, FLIP_X }, { S_CAR_DIAG, FLIP_X },
    };
    u8 i;
    s16 x, y;
    for (i = 0; i < CARS; i++)
        if (seen(&cars[i].at, &x, &y)) {
            u8 turn = (u8)((u8)(cars[i].heading >> 8) - view.angle + 16) >> 5;
            sprite(x - 8, y - 8, look[turn].tile, ATTR(i, 3) | look[turn].flip, 1);
        }
    for (i = 0; i < 8; i++)
        if (marks[i]) {
            marks[i]--;
            if (seen(&smoke[i].at, &x, &y)) sprite(x - 4, y - 4, S_SMOKE, ATTR(0, 2), 0);
        }
}

static void number(s16 x, s16 y, u32 v, u8 digits, u8 pal)
{
    while (digits--) {
        sprite(x + digits * 8, y, S_N0 + (u16)(v % 10), ATTR(pal, 3), 0);
        v /= 10;
    }
}

/* m:ss.hh, sixty ticks in a second. */
static void clock_at(s16 x, s16 y, u32 ticks, u8 pal)
{
    u16 seconds = (u16)(ticks / 60), rest = (u16)(ticks % 60);
    number(x, y, seconds / 60, 1, pal);
    sprite(x + 8, y, S_COLON, ATTR(pal, 3), 0);
    number(x + 16, y, seconds % 60, 2, pal);
    sprite(x + 32, y, S_DOT, ATTR(pal, 3), 0);
    number(x + 40, y, (u32)rest * 100 / 60, 2, pal);
}

static void start(void)
{
    u8 i;
    for (i = 0; i < CARS; i++) car_start(i);
    race.clock = 0;
    race.off = 0;
    race.stage = COUNTDOWN;
    race.timer = 180;
    race.winner = 255;
    view.at = cars[0].at;
    view.angle = 0;
    view.scale = 256;
}

static void track_show(void)
{
    track_make(race.track);
    WaitForVBlank();
    setBrightness(0);
    setScreenOff();
    dmaCopyVram7(&ground[0][0], 0, sizeof(ground), 0x00, 0x1800);
    WaitForVBlank();
    setScreenOn();
}

static void drive(void)
{
    u8 i;
    race.clock++;
    for (i = 0; i < CARS; i++) {
        struct car *c = &cars[i];
        car_tick(c, i || c->done ? driver_keys(c) : pad);
        if (c->done && race.winner == 255) race.winner = i;
        if ((c->on == SAND || c->on == GRASS) && (race.clock & 7) == i * 2 && c->speed > 200) {
            smoke[smoke_next].at = c->at;
            marks[smoke_next] = 24;
            smoke_next = (smoke_next + 1) & 7;
        }
    }
    cars_meet();
    places();
    if (cars[0].on < ROAD || cars[0].on == WATER) race.off++;
}

static void tick(void)
{
    u8 i;
    switch (race.stage) {
    case MENU:
        view.angle++;
        view_follow(&cars[0]);
        number(124, 180, race.track + 1, 1, 2);
        if (pressed & (KEY_LEFT | KEY_RIGHT)) {
            race.track ^= 1;
            track_show();
            for (i = 0; i < CARS; i++) car_start(i);
        }
        if (pressed & KEY_START) start();
        break;
    case COUNTDOWN:
        view_follow(&cars[0]);
        number(124, 60, race.timer / 60 + 1, 1, 0);
        if (--race.timer == 0) race.stage = RACING;
        break;
    case FINISHED:
        for (i = 0; i < CARS; i++) {
            number(76, 60 + i * 16, i + 1, 1, order[i]);
            clock_at(100, 60 + i * 16, cars[order[i]].time, order[i]);
        }
        if (race.timer < 60) race.timer++;
        else if (pressed & KEY_START) {
            race.stage = MENU;
            for (i = 0; i < CARS; i++) car_start(i);
            break;
        }
        /* fallthrough */
    case RACING:
        drive();
        view_follow(&cars[0]);
        if (race.stage == FINISHED) break;
        clock_at(8, 8, cars[0].time, 0);
        if (cars[0].best != 0xffffffffUL) clock_at(8, 20, cars[0].best, 2);
        number(232, 8, cars[0].place + 1, 1, 3);
        number(224, 208, (u32)ABS(cars[0].speed) * 3 >> 4, 3, 1);
        if (cars[0].done) {
            race.stage = FINISHED;
            race.timer = 0;
        }
        break;
    }
}

int main(void)
{
    u8 i;
    kit_video();
    dmaCopyVram7((u8 *)art_mode7, 0, art_mode7_size, 0x80, 0x1900);
    setMode7(0x80);
    track_show();
    for (i = 0; i < CARS; i++) car_start(i);
    view.at = cars[0].at;
    view.scale = 256;
    while (1) {
        kit_frame();
        view_show();
        tick();
        draw();
        sprites_end();
        game_tick++;
    }
    return 0;
}
