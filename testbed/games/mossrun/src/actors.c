/* Everything that moves. */
#include "mossrun.h"

struct player player;
struct enemy enemies[12];
struct spark sparks[16];

#define GRAVITY 48
#define FALL_MAX 0x480
#define RUN_MAX 0x220
#define ACCEL 24
#define JUMP (-0x4c0)
#define PX(v) ((s16)((v) >> SHIFT))

static u8 blocked(struct body *b, s16 x, s16 y)
{
    s16 cx, cy;
    for (cy = y; cy < y + b->h + 15; cy += 16) {
        s16 ty = MIN(cy, y + b->h - 1);
        for (cx = x; cx < x + b->w + 15; cx += 16)
            if (flags_at(MIN(cx, x + b->w - 1), ty) & SOLID) return 1;
    }
    return 0;
}

/* Moves a body by its speed; bits: 1 hit a wall, 2 landed, 4 hit its head. */
u8 move(struct body *b)
{
    u8 hit = 0;
    s32 to = b->x + b->vx;
    if (b->vx && blocked(b, PX(to), PX(b->y))) {
        s16 cell = b->vx > 0 ? ((PX(to) + b->w - 1) & ~15) - b->w : (PX(to) & ~15) + 16;
        to = (s32)cell << SHIFT;
        b->vx = 0;
        hit |= 1;
    }
    b->x = to;
    to = b->y + b->vy;
    b->grounded = 0;
    if (blocked(b, PX(b->x), PX(to))) {
        if (b->vy >= 0) {
            to = (s32)(((PX(to) + b->h - 1) & ~15) - b->h) << SHIFT;
            b->grounded = 1;
            hit |= 2;
        } else {
            to = (s32)((PX(to) & ~15) + 16) << SHIFT;
            hit |= 4;
        }
        b->vy = 0;
    }
    b->y = to;
    return hit;
}

void player_start(s16 x)
{
    s16 y = 0;
    while (!(flags_at(x + 4, y + 14) & SOLID) && y < 200) y += 16;
    player.b.x = (s32)x << SHIFT;
    player.b.y = (s32)(y - 16) << SHIFT;
    player.b.vx = player.b.vy = 0;
    player.b.w = 10;
    player.b.h = 14;
    player.b.facing = 0;
    player.b.grounded = player.climbing = 0;
    player.coyote = player.jump_buffer = 0;
    player.hurt = 60;
}

void hurt_player(void)
{
    if (player.hurt || mode != PLAY) return;
    burst(PX(player.b.x), PX(player.b.y), 8, S_CHIP);
    mode = DYING;
    mode_time = 0;
    player.b.vy = -0x300;
}

static void touch_cells(void)
{
    s16 x = PX(player.b.x) + 5, y = PX(player.b.y) + 7;
    u8 c = cell_at(x, y);
    if (flags_at(x, y + 6) & DEADLY) hurt_player();
    if (!(flags_at(x, y) & TAKE)) return;
    switch (c) {
    case COIN:
        coins++;
        points += 50 + 10 * (u32)stage;
        if (coins % 50 == 0) player.lives++;
        level_set(x >> 4, y >> 4, AIR);
        burst(x, y, 4, S_SPARK);
        break;
    case FLAG:
        if (player.checkpoint < x) {
            player.checkpoint = x & ~15;
            points += 200;
            burst(x, y - 8, 6, S_SPARK);
        }
        break;
    case DOOR:
        mode = CLEARED;
        mode_time = 0;
        break;
    }
}

void player_tick(void)
{
    struct body *b = &player.b;
    s16 want = 0;
    u8 on_ladder = flags_at(PX(b->x) + 5, PX(b->y) + 12) & CLIMB;
    if (pad & KEY_LEFT) want = -RUN_MAX;
    if (pad & KEY_RIGHT) want = RUN_MAX;
    if (pad & KEY_Y) want += want >> 1;
    if (want) b->facing = want < 0;
    if (player.hurt) player.hurt--;

    if (on_ladder && (pad & (KEY_UP | KEY_DOWN))) player.climbing = 1;
    if (!on_ladder) player.climbing = 0;
    if (b->vx < want) b->vx = MIN(b->vx + ACCEL, want);
    else if (b->vx > want) b->vx = MAX(b->vx - ACCEL, want);

    if (pressed & KEY_B) player.jump_buffer = 6;
    else if (player.jump_buffer) player.jump_buffer--;
    if (b->grounded) player.coyote = 5;
    else if (player.coyote) player.coyote--;

    if (player.climbing) {
        b->vy = pad & KEY_UP ? -0x140 : pad & KEY_DOWN ? 0x140 : 0;
        b->vx >>= 1;
        player.coyote = 5;
    } else
        b->vy = MIN(b->vy + GRAVITY, FALL_MAX);
    if (player.jump_buffer && player.coyote) {
        b->vy = JUMP - (ABS(b->vx) >> 2);
        player.jump_buffer = player.coyote = player.climbing = 0;
    }
    if (b->vy < -0x180 && !(pad & KEY_B)) b->vy = -0x180; /* a short press jumps low */
    move(b);
    if (b->grounded && b->vx) player.frame += ABS(b->vx) >> 6;
    if (PX(b->y) > LEVEL_H * 16) {
        player.hurt = 0;
        hurt_player();
    } else
        touch_cells();
}

void spawn(u8 kind, s16 x, s16 y)
{
    struct enemy *e;
    for (e = enemies; e < enemies + COUNT(enemies); e++)
        if (e->kind == NONE) {
            e->b.x = (s32)x << SHIFT;
            e->b.y = (s32)y << SHIFT;
            e->b.vx = kind == SLUG ? -0x60 : 0;
            e->b.vy = 0;
            e->b.w = 14;
            e->b.h = kind == BAT ? 10 : 15;
            e->b.grounded = 0;
            e->b.facing = 1;
            e->home = y;
            e->kind = kind;
            e->timer = x & 63;
            e->hp = kind == FROG ? 2 : 1;
            e->phase = 0;
            e->seen = 0;
            return;
        }
}

static void slug(struct enemy *e)
{
    s16 ahead = PX(e->b.x) + (e->b.vx < 0 ? -1 : e->b.w);
    if (e->b.grounded && !(flags_at(ahead, PX(e->b.y) + e->b.h + 2) & SOLID)) e->b.vx = -e->b.vx;
    else {
        s16 v = e->b.vx;
        e->b.vy += GRAVITY;
        if (move(&e->b) & 1) e->b.vx = -v;
    }
    e->b.facing = e->b.vx < 0;
}

static void frog(struct enemy *e)
{
    e->b.vy = MIN(e->b.vy + GRAVITY, FALL_MAX);
    if (e->b.grounded) {
        e->b.vx = 0;
        if (++e->timer >= 50) {
            s16 d = PX(player.b.x) - PX(e->b.x);
            e->timer = rnd() & 15;
            e->b.facing = d < 0;
            e->b.vx = d < 0 ? -0x100 : 0x100;
            e->b.vy = ABS(d) < 48 ? -0x400 : -0x300;
        }
    }
    move(&e->b);
}

static void bat(struct enemy *e)
{
    s16 dx = PX(player.b.x) - PX(e->b.x);
    e->phase += 3;
    e->b.y = ((s32)e->home << SHIFT) + (s32)sine(e->phase) * 20;
    if (ABS(dx) < 100) {
        e->b.vx += dx < 0 ? -6 : 6;
        e->b.vx = MAX(-0x140, MIN(0x140, e->b.vx));
    } else
        e->b.vx -= e->b.vx >> 4;
    e->b.x += e->b.vx;
    e->b.facing = e->b.vx < 0;
}

static void gem(struct enemy *e)
{
    e->phase += 4;
    e->b.y = ((s32)e->home << SHIFT) + (s32)sine(e->phase) * 4;
}

static void (*const think[])(struct enemy *) = { 0, slug, frog, bat, gem };

static u8 touching(const struct body *a, const struct body *b)
{
    s32 dx = a->x - b->x, dy = a->y - b->y;
    return dx < (s32)b->w << SHIFT && dx > -((s32)a->w << SHIFT) && dy < (s32)b->h << SHIFT && dy > -((s32)a->h << SHIFT);
}

void enemies_tick(void)
{
    u8 i;
    for (i = 0; i < COUNT(enemies); i++) {
        struct enemy *e = &enemies[i];
        s16 x;
        if (e->kind == NONE) continue;
        x = PX(e->b.x) - camera;
        if (x < -64 || x > 320) continue;
        e->seen++;
        think[e->kind](e);
        if (PX(e->b.y) > LEVEL_H * 16) {
            e->kind = NONE;
            continue;
        }
        if (mode != PLAY || !touching(&player.b, &e->b)) continue;
        if (e->kind == GEM) {
            points += 500;
            time_left += 10;
            burst(PX(e->b.x), PX(e->b.y), 8, S_SPARK);
            e->kind = NONE;
        } else if (player.b.vy > 0 && player.b.y + (8 << SHIFT) < e->b.y + ((s32)e->b.h << SHIFT)) {
            player.b.vy = pad & KEY_B ? JUMP : -0x280;
            points += 100 * (u32)e->kind;
            burst(PX(e->b.x), PX(e->b.y), 5, S_CHIP);
            if (--e->hp == 0) e->kind = NONE;
        } else
            hurt_player();
    }
}

void burst(s16 x, s16 y, u8 n, u8 kind)
{
    struct spark *s = sparks;
    u8 i;
    for (i = 0; i < COUNT(sparks) && n; i++, s++)
        if (!s->life) {
            u16 r = rnd();
            s->x = x;
            s->y = y;
            s->vx = (s8)(r & 7) - 3;
            s->vy = -(s8)(r >> 4 & 3) - 1;
            s->life = 16 + (r >> 8 & 15);
            s->kind = kind;
            n--;
        }
}

void sparks_tick(void)
{
    u8 i;
    for (i = 0; i < COUNT(sparks); i++) {
        struct spark *s = &sparks[i];
        if (!s->life) continue;
        s->x += s->vx;
        s->y += s->vy;
        if (!(--s->life & 3) && s->vy < 5) s->vy++;
    }
}
