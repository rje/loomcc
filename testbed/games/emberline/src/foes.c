/* The foes, and the script that sends them. */
#include "emberline.h"

struct foe foes[FOES];
struct boss boss;
struct waves waves;

enum { END, WAIT, SEND, ROW, LOOP, NEXT, BOSS, LEVEL };

/* A little program for each stage. */
static const u8 stage[] = {
    WAIT, 40,
    ROW, MOTH, 4, 40, 40,
    WAIT, 90,
    LOOP, 3,
        SEND, DART, 30, SEND, DART, 200,
        WAIT, 35,
        SEND, DART, 115,
        WAIT, 35,
    NEXT,
    SEND, ORB, 60, SEND, ORB, 180,
    WAIT, 120,
    LOOP, 2,
        ROW, WASP, 3, 50, 60,
        WAIT, 80,
        SEND, POD, 110,
        WAIT, 60,
    NEXT,
    ROW, MOTH, 6, 20, 36,
    WAIT, 100,
    BOSS,
    LEVEL,
    END
};

struct kind_info {
    u8 hp;
    u8 worth;
    void (*start)(struct foe *);
    void (*think)(struct foe *);
};

u8 aim_at_ship(s16 x, s16 y)
{
    return direction((ship.x - x) >> 3, (ship.y - y) >> 3);
}

static void orbit_start(struct foe *f)
{
    f->m.orbit.angle = (u8)f->x;
    f->m.orbit.radius = 24;
    f->m.orbit.centre = f->x;
}

static void moth(struct foe *f)
{
    f->m.orbit.angle += 3;
    f->x = f->m.orbit.centre + ((sine(f->m.orbit.angle) * f->m.orbit.radius) >> 4);
    f->y += 12;
    if ((f->age & 63) == 40) ember_add(f->x + 64, f->y + 128, aim_at_ship(f->x, f->y), 24);
}

static void dive_start(struct foe *f)
{
    f->m.dive.vx = 0;
    f->m.dive.vy = 44;
}

static void dart(struct foe *f)
{
    if (f->age < 30) f->m.dive.vx += f->x < ship.x ? 1 : -1;
    else f->m.dive.vy += 2;
    f->x += f->m.dive.vx;
    f->y += f->m.dive.vy;
}

static void gun_start(struct foe *f)
{
    f->m.gun.wait = 50;
    f->m.gun.burst = 0;
    f->m.gun.aim = 64;
}

static void orb(struct foe *f)
{
    if (f->y < 60 << FP) f->y += 20;
    else if (f->age > 400) f->y -= 24;
    if (--f->m.gun.wait == 0) {
        ember_fan(f->x + 64, f->y + 64, f->m.gun.aim, 6, 43, 18);
        f->m.gun.aim += 11;
        f->m.gun.wait = 45 - field.level * 4;
    }
}

static void wasp(struct foe *f)
{
    f->y += 8 + (f->age >> 5);
    f->x += sine((u8)(f->age * 4)) >> 4;
    if (f->m.gun.burst) {
        if ((f->age & 7) == 0) {
            ember_add(f->x + 64, f->y + 128, f->m.gun.aim, 34);
            f->m.gun.burst--;
        }
    } else if (--f->m.gun.wait == 0) {
        f->m.gun.wait = 70;
        f->m.gun.burst = 3;
        f->m.gun.aim = aim_at_ship(f->x, f->y);
    }
}

static void pod(struct foe *f)
{
    f->y += 10;
    f->carries = 1;
}

static const struct kind_info kinds[FOE_KINDS] = {
    { 0, 0, 0, 0 },
    { 3, 10, orbit_start, moth },
    { 5, 15, dive_start, dart },
    { 24, 80, gun_start, orb },
    { 9, 30, gun_start, wasp },
    { 12, 25, 0, pod },
};

void foes_clear(void)
{
    u8 i;
    for (i = 0; i < FOES; i++) foes[i].kind = GONE;
    for (i = 0; i < EMBERS; i++) ember_life[i] = 0;
    for (i = 0; i < SHOTS; i++) shot_kind[i] = 0;
    for (i = 0; i < COUNT(drops); i++) drops[i].on = 0;
    boss.on = 0;
}

static void send(u8 kind, u8 x, s16 y)
{
    u8 i;
    for (i = 0; i < FOES; i++) {
        struct foe *f = foes + i;
        if (f->kind) continue;
        f->kind = kind;
        f->x = (s16)x << FP;
        f->y = y << FP;
        f->age = 0;
        f->flash = 0;
        f->carries = (rnd() & 15) == 0;
        f->hp = kinds[kind].hp + field.level * 2;
        if (kinds[kind].start) kinds[kind].start(f);
        return;
    }
}

void foe_damage(struct foe *f, u8 n)
{
    f->flash = 3;
    if (f->hp > n) {
        f->hp -= n;
        return;
    }
    award(kinds[f->kind].worth * 10);
    fire_add(f->x, f->y, f->kind == ORB);
    if (f->carries) drop_add(f->x + 64, f->y + 64);
    if (field.level > 1 && f->kind == MOTH) ember_add(f->x + 64, f->y + 64, aim_at_ship(f->x, f->y), 20);
    f->kind = GONE;
    waves.kills++;
}

void foes_tick(void)
{
    u8 i;
    for (i = 0; i < FOES; i++) {
        struct foe *f = &foes[i];
        if (f->kind == GONE) continue;
        f->age++;
        if (f->flash) f->flash--;
        kinds[f->kind].think(f);
        if (f->y > 232 << FP || f->y < -(40 << FP) || f->x < -(40 << FP) || f->x > 280 << FP) {
            f->kind = GONE;
            continue;
        }
        if (ABS(f->x - ship.x) < 160 && ABS(f->y - ship.y) < 160) {
            foe_damage(f, 8);
            ship_hit();
        }
    }
}

void waves_start(void)
{
    waves.at = waves.wait = 0;
    waves.loops = waves.depth = 0;
}

void waves_tick(void)
{
    if (boss.on) return;
    if (waves.wait) {
        waves.wait--;
        return;
    }
    for (;;) {
        const u8 *op = &stage[waves.at];
        u8 i;
        switch (op[0]) {
        case WAIT:
            waves.wait = op[1];
            waves.at += 2;
            return;
        case SEND:
            send(op[1], op[2], -20);
            waves.at += 3;
            break;
        case ROW:
            for (i = 0; i < op[2]; i++) send(op[1], op[3] + i * op[4], -20 - (s16)i * 6);
            waves.at += 5;
            break;
        case LOOP:
            waves.loops = op[1];
            waves.at += 2;
            waves.back = waves.at;
            waves.depth = 1;
            break;
        case NEXT:
            if (--waves.loops) waves.at = waves.back;
            else {
                waves.at++;
                waves.depth = 0;
            }
            break;
        case BOSS:
            boss.x = 128 << FP;
            boss.y = -(40 << FP);
            boss.hp = 260 + 90 * field.level;
            boss.age = 0;
            boss.stage = boss.spin = boss.flash = 0;
            boss.on = 1;
            waves.at++;
            return;
        case LEVEL:
            waves.at = 0;
            field.level++; /* 816-tcc has the wrong value for ++ of a bit-field */
            if (field.level == 3) phase = WON;
            return;
        default:
            return;
        }
    }
}

static void boss_enter(void)
{
    if ((boss.y += 16) >= 60 << FP) boss.stage = 1;
}

static void boss_sweep(void)
{
    boss.x = (128 << FP) + sine((u8)boss.age) * 5;
    if (boss.age % 40 == 0) ember_fan(boss.x, boss.y + 128, aim_at_ship(boss.x, boss.y), 5, 10, 30);
    if (boss.hp < 180) boss.stage = 2;
}

static void boss_spiral(void)
{
    s16 d = (128 << FP) - boss.x;
    boss.x += d / 16;
    if (!(boss.age & 3)) {
        ember_add(boss.x, boss.y, boss.spin, 22);
        ember_add(boss.x, boss.y, boss.spin + 128, 22);
        boss.spin += 13;
    }
    if (boss.hp < 80) boss.stage = 3;
}

static void boss_rage(void)
{
    boss.x += boss.x < ship.x ? 10 : -10;
    /* Not `sine(...) >> 1`: 816-tcc forgets the sign of a call's result there. */
    boss.y = (60 << FP) + sine((u8)(boss.age * 3)) / 2;
    if (boss.age % 24 == 0) ember_fan(boss.x, boss.y, (u8)rnd(), 8, 32, 26);
}

void boss_tick(void)
{
    static void (*const stages[4])(void) = { boss_enter, boss_sweep, boss_spiral, boss_rage };
    if (!boss.on) return;
    boss.age++;
    if (boss.flash) boss.flash--;
    stages[boss.stage]();
    if (ABS(boss.x - ship.x - 128) < 400 && ABS(boss.y - ship.y - 128) < 300) ship_hit();
    if (boss.hp <= 0) {
        s8 i;
        for (i = -2; i <= 2; i++) fire_add(boss.x + i * 128 - 128, boss.y + (i & 1) * 160 - 128, 1);
        award(5000);
        boss.on = 0;
        waves.wait = 150;
        field.beaten++;
    }
}
