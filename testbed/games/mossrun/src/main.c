/* Mossrun: a platform game. */
#include "mossrun.h"

s16 camera;
u32 points;
u16 coins, time_left;
u8 mode, stage;
u16 mode_time;

struct score table[5] = { { 20000, "MOS" }, { 12000, "FRN" }, { 6000, "IVY" }, { 2500, "ELM" }, { 500, "OAK" } };

static struct { u32 points; u16 coins, time; u8 stage, lives; } shown; /* by the hud */
static u16 sky[32 * 32];

/* Puts a score in the table if it is good enough; its place, or 255. */
u8 score_enter(u32 v, const char *name)
{
    u8 i, at = 255;
    struct score s;
    s.points = v;
    for (i = 0; i < 4; i++) s.name[i] = name[i];
    for (i = 0; i < COUNT(table); i++)
        if (s.points > table[i].points) {
            struct score t = table[i];
            table[i] = s;
            s = t;
            if (at == 255) at = i;
        }
    return at;
}

static void put2(u8 x, u8 y, u16 tile)
{
    u16 *p = &sky[(y << 5) + x];
    p[0] = tile | 0x800;
    p[1] = (tile + 1) | 0x800;
    p[32] = (tile + 2) | 0x800;
    p[33] = (tile + 3) | 0x800;
}

static void sky_make(void)
{
    u8 x, y;
    u16 i;
    for (i = 0; i < COUNT(sky); i++) sky[i] = 0;
    for (x = 0; x < 32; x += 2) {
        u8 h = 18 + ((sine(x * 8) + 256) >> 7) * 2;
        put2(x, h, T_HILL);
        for (y = h + 2; y < 32; y += 2) put2(x, y, T_FAR);
    }
    for (i = 0; i < 6; i++) put2((i * 10 + 3) & 30, 3 + (i * 5 & 7), T_CLOUD);
    dmaCopyVram((u8 *)sky, VRAM_BG2, sizeof(sky));
}

static void stage_start(void)
{
    player.checkpoint = 32;
    level_make(stage);
    camera = 0;
    time_left = 300;
}

static void screen_redraw(void)
{
    WaitForVBlank();
    setScreenOff();
    level_draw_all();
    setScreenOn();
}

static void respawn(void)
{
    player_start(player.checkpoint);
    camera = MAX(0, MIN(player.checkpoint - 100, LEVEL_W * 16 - 256));
    screen_redraw();
}

static void game_start(void)
{
    points = 0;
    coins = 0;
    stage = 1;
    player.lives = 3;
    stage_start();
    respawn();
    text_clear();
    shown.stage = 0;
    mode = PLAY;
}

static void camera_follow(void)
{
    s16 x = (s16)(player.b.x >> SHIFT) - 120 + (player.b.facing ? -24 : 24);
    s16 d;
    x = MAX(0, MIN(x, LEVEL_W * 16 - 256));
    d = x - camera;
    if (d > 6) d = 6;
    if (d < -6) d = -6;
    camera += d;
}

static void hud(void)
{
    if (shown.points == points && shown.coins == coins && shown.time == time_left && shown.stage == stage &&
        shown.lives == player.lives)
        return;
    shown.points = points;
    shown.coins = coins;
    shown.time = time_left;
    shown.stage = stage;
    shown.lives = player.lives;
    text_at(1, 1, 0, "SCORE");
    text_number(7, 1, 1, points, 7);
    text_format(16, 1, 0, "COINS %u  ", coins);
    text_at(26, 1, 0, "T");
    text_number(28, 1, time_left < 50 ? 3 : 0, time_left, 3);
    text_format(1, 2, 2, "STAGE %d LIVES %d ", stage, player.lives);
}

static void show_table(u8 y, u8 mark)
{
    u8 i;
    for (i = 0; i < COUNT(table); i++) {
        text_format(9, y + i * 2, i == mark ? 1 : 0, "%d %s", i + 1, table[i].name);
        text_number(16, y + i * 2, i == mark ? 1 : 0, table[i].points, 7);
    }
}

void draw(void)
{
    static const u8 run[4] = { S_HERO_STAND, S_HERO_RUN, S_HERO_STAND, S_HERO_JUMP };
    static const u8 look[] = { 0, S_SLUG, S_FROG, S_BAT, S_GEM };
    u8 i;
    if (mode != TITLE && mode != OVER) {
        s16 x = (s16)(player.b.x >> SHIFT) - camera - 3, y = (s16)(player.b.y >> SHIFT) - 1;
        u16 t = S_HERO_JUMP;
        if (player.climbing) t = S_HERO_CLIMB;
        else if (player.b.grounded) t = player.b.vx ? run[player.frame >> 4 & 3] : S_HERO_STAND;
        if (!(player.hurt & 4)) sprite(x, y, t, ATTR(0, 2) | (player.b.facing ? FLIP_X : 0), 1);
        for (i = 0; i < COUNT(enemies); i++) {
            const struct enemy *e = &enemies[i];
            if (e->kind)
                sprite((s16)(e->b.x >> SHIFT) - camera - 1, (s16)(e->b.y >> SHIFT) - 1, look[e->kind],
                       ATTR(1, 2) | (e->b.facing ? FLIP_X : 0), 1);
        }
        for (i = 0; i < COUNT(sparks); i++)
            if (sparks[i].life) sprite(sparks[i].x - camera, sparks[i].y, sparks[i].kind, ATTR(0, 2), 0);
    }
    sprites_end();
}

static void tick(void)
{
    mode_time++;
    switch (mode) {
    case TITLE:
        text_at(12, 5, 1, "MOSSRUN");
        text_at(10, 23, mode_time & 32 ? 0 : 2, "PRESS START");
        show_table(10, 255);
        if (pressed & KEY_START) game_start();
        break;
    case PLAY:
        player_tick();
        enemies_tick();
        if (game_tick % 60 == 0 && time_left && --time_left == 0) {
            player.hurt = 0;
            hurt_player();
        }
        camera_follow();
        level_scroll();
        hud();
        break;
    case DYING:
        player.b.vy = MIN(player.b.vy + 40, 0x400);
        player.b.y += player.b.vy;
        enemies_tick();
        if (mode_time > 70) {
            if (--player.lives) {
                respawn();
                mode = PLAY;
            } else {
                u8 at = score_enter(points, "YOU");
                text_clear();
                text_at(11, 5, 3, "GAME OVER");
                show_table(10, at);
                mode = OVER;
            }
            mode_time = 0;
        }
        break;
    case CLEARED:
        if (mode_time == 1) text_format(9, 10, 1, "STAGE %d CLEAR", stage);
        if (time_left) {
            u8 n = time_left > 5 ? 5 : (u8)time_left;
            time_left -= n;
            points += n * 10;
            hud();
        } else if (mode_time > 90) {
            stage++;
            stage_start();
            text_clear();
            shown.stage = 0;
            respawn();
            mode = PLAY;
            mode_time = 0;
        }
        break;
    case OVER:
        if (mode_time > 60 && (pressed & KEY_START)) {
            text_clear();
            mode = TITLE;
        }
        break;
    }
    sparks_tick();
}

int main(void)
{
    kit_video();
    sky_make();
    stage = 1;
    level_make(1);
    level_draw_all();
    setScreenOn();
    while (1) {
        kit_frame();
        bgSetScroll(0, camera, 0);
        bgSetScroll(1, camera >> 2, 0);
        tick();
        draw();
        game_tick++;
    }
    return 0;
}
