/* The player's ship, everything that is shot, and what is left behind. */
#include "emberline.h"

struct ship ship;
s16 shot_x[SHOTS], shot_y[SHOTS];
u8 shot_kind[SHOTS]; /* 0 none, 1 straight, 2 left, 3 right, 4 wave */
s16 ember_x[EMBERS], ember_y[EMBERS];
s8 ember_vx[EMBERS], ember_vy[EMBERS];
u8 ember_life[EMBERS];
struct fire fires[12];
struct drop drops[4];
struct flags field;
u32 points, best;

static const s8 shot_dx[5] = { 0, 0, -20, 20, 0 };
static const u8 shot_damage[5] = { 0, 3, 2, 2, 4 };

void award(u16 n)
{
    u32 before = points;
    points += (u32)n * (field.level + 1);
    if (points > best) best = points;
    /* Another ship for every 20,000 points. */
    if (points / 20000 != before / 20000 && ship.lives < 9) ship.lives++;
}

void ship_start(void)
{
    ship.x = 120 << FP;
    ship.y = 180 << FP;
    ship.power = 1;
    ship.shield = 0;
    ship.cool = 0;
    ship.safe = 90;
    ship.tilt = 0;
}

static void shoot(s16 dx, u8 kind)
{
    u8 i;
    for (i = 0; i < SHOTS; i++)
        if (!shot_kind[i]) {
            shot_kind[i] = kind;
            shot_x[i] = ship.x + dx * 16 + 64;
            shot_y[i] = ship.y - 64;
            return;
        }
}

void ship_tick(void)
{
    s16 speed = pad & KEY_L ? 14 : 30;
    s8 tilt = 0;
    if (pad & KEY_LEFT) { ship.x -= speed; tilt = -1; }
    if (pad & KEY_RIGHT) { ship.x += speed; tilt = 1; }
    if (pad & KEY_UP) ship.y -= speed;
    if (pad & KEY_DOWN) ship.y += speed;
    ship.x = MAX(0, MIN(ship.x, 240 << FP));
    ship.y = MAX(24 << FP, MIN(ship.y, 204 << FP));
    if (tilt && ship.tilt < 8 && ship.tilt > -8) ship.tilt += tilt;
    else if (!tilt && ship.tilt) ship.tilt -= ship.tilt > 0 ? 1 : -1;
    if (ship.safe) ship.safe--;
    if (ship.cool) ship.cool--;
    else if (pad & KEY_B) {
        ship.cool = 7 - (ship.power >> 1);
        switch (ship.power) {
        case 4:
        case 3:
            shoot(0, 4);
            /* fall through */
        case 2:
            shoot(-3, 2);
            shoot(3, 3);
            /* fall through */
        default:
            shoot(0, 1);
        }
    }
    if ((pressed & KEY_Y) && ship.bombs && !field.bombing) {
        ship.bombs--;
        field.bombing = 31;
        field.shake = 7;
    }
    if (field.bombing) {
        u8 i;
        if (!(field.bombing & 7))
            for (i = 0; i < FOES; i++)
                if (foes[i].kind) foe_damage(&foes[i], 4);
        for (i = 0; i < EMBERS; i++) ember_life[i] = 0;
        field.bombing--;
    }
    if (field.shake && (game_tick & 3) == 0) field.shake--;
}

void ship_hit(void)
{
    if (ship.safe || phase != FIGHT) return;
    fire_add(ship.x, ship.y, 1);
    field.shake = 5;
    if (ship.shield) {
        ship.shield--;
        ship.safe = 40;
        return;
    }
    if (ship.power > 1) ship.power--;
    if (--ship.lives == 0) {
        phase = LOST;
        return;
    }
    ship.safe = 120;
    ship.bombs = 2;
}

/* The foe a point is in, or 255. */
static u8 foe_under(s16 x, s16 y)
{
    u8 i;
    const struct foe *f = foes;
    for (i = 0; i < FOES; i++, f++) {
        s16 dx, dy;
        if (!f->kind) continue;
        dx = x - f->x;
        dy = y - f->y;
        if (dx >= -48 && dx < 240 && dy >= -32 && dy < 240) return i;
    }
    return 255;
}

void shots_tick(void)
{
    u8 i, k;
    ship.shots_live = 0;
    for (i = 0; i < SHOTS; i++) {
        u8 kind = shot_kind[i];
        if (!kind) continue;
        shot_x[i] += shot_dx[kind];
        if (kind == 4) shot_x[i] += sine((u8)(shot_y[i] >> 2)) >> 4;
        shot_y[i] -= 104;
        if (shot_y[i] < 0 || shot_x[i] < -64 || shot_x[i] > 256 << FP) {
            shot_kind[i] = 0;
            continue;
        }
        k = foe_under(shot_x[i], shot_y[i]);
        if (k != 255) {
            foe_damage(&foes[k], shot_damage[kind]);
            shot_kind[i] = 0;
        } else if (boss.on && ABS(shot_x[i] - boss.x) < 26 * 16 && ABS(shot_y[i] - boss.y) < 20 * 16) {
            u8 core = ABS(shot_x[i] - boss.x) < 9 * 16;
            boss.hp -= core ? shot_damage[kind] : 1;
            boss.flash = core ? 4 : 1;
            award(core ? 20 : 5);
            shot_kind[i] = 0;
        } else
            ship.shots_live++;
    }
}

void ember_add(s16 x, s16 y, u8 angle, u8 speed)
{
    u8 i;
    for (i = 0; i < EMBERS; i++)
        if (!ember_life[i]) {
            ember_x[i] = x;
            ember_y[i] = y;
            ember_vx[i] = (s8)((cosine(angle) * speed) >> 8);
            ember_vy[i] = (s8)((sine(angle) * speed) >> 8);
            ember_life[i] = 200;
            return;
        }
}

void ember_fan(s16 x, s16 y, u8 angle, u8 n, u8 step, u8 speed)
{
    angle -= (n - 1) * step / 2;
    while (n--) {
        ember_add(x, y, angle, speed);
        angle += step;
    }
}

void embers_tick(void)
{
    u8 i;
    s16 sx = ship.x + 64, sy = ship.y + 64;
    for (i = 0; i < EMBERS; i++) {
        if (!ember_life[i]) continue;
        ember_life[i]--;
        ember_x[i] += ember_vx[i];
        ember_y[i] += ember_vy[i];
        if (ember_x[i] < -128 || ember_x[i] > 4096 || ember_y[i] < -128 || ember_y[i] > 3584) {
            ember_life[i] = 0;
            continue;
        }
        if ((u16)(ember_x[i] - sx + 48) < 96 && (u16)(ember_y[i] - sy + 56) < 112) {
            ember_life[i] = 0;
            ship_hit();
        } else if ((u16)(ember_x[i] - sx + 160) < 320 && (u16)(ember_y[i] - sy + 160) < 320)
            points++; /* that was close */
    }
}

void fire_add(s16 x, s16 y, u8 big)
{
    static u8 next;
    fires[next].x = x;
    fires[next].y = y;
    fires[next].age = 1;
    fires[next].big = big;
    if (++next == COUNT(fires)) next = 0;
}

void fires_tick(void)
{
    struct fire *f;
    for (f = fires; f != fires + COUNT(fires); ++f)
        if (f->age && ++f->age > (f->big ? 24 : 12)) f->age = 0;
}

void drop_add(s16 x, s16 y)
{
    u8 i = 0;
    while (i < COUNT(drops) && drops[i].on) i++;
    if (i == COUNT(drops)) return;
    drops[i].x = x;
    drops[i].y = y;
    drops[i].kind = rnd_below(3);
    drops[i].on = 1;
}

void drops_tick(void)
{
    u8 i;
    for (i = 0; i < COUNT(drops); i++) {
        struct drop *d = &drops[i];
        if (!d->on) continue;
        d->y += 14;
        if (d->y > 224 << FP) d->on = 0;
        if (ABS(d->x - ship.x - 64) > 200 || ABS(d->y - ship.y - 64) > 200) continue;
        d->on = 0;
        award(250);
        switch (d->kind) {
        case 0:
            if (ship.power < 4) ship.power++;
            else award(1000);
            break;
        case 1:
            if (ship.shield < 3) ship.shield++;
            break;
        case 2:
            if (ship.bombs < 5) ship.bombs++;
            break;
        }
    }
}
