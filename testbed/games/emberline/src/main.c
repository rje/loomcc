/* Emberline: a shooter. */
#include "emberline.h"

u8 phase;
static u16 phase_time;
static u16 stars[32 * 32];
/* For the interrupt. */
static u16 scroll;
static s8 shaking;
static u16 blanks;

/* Runs in every vertical blanking, also when a tick takes longer than a
   frame: in the middle of whatever the game computes. */
static void blank(void)
{
    u16 y = scroll;
    blanks++;
    REG_BG1VOFS = (u8)(y * 3 / 2);
    REG_BG1VOFS = (u8)((y * 3 / 2) >> 8);
    REG_BG2VOFS = (u8)(y / 2);
    REG_BG2VOFS = (u8)((y / 2) >> 8);
    REG_BG1HOFS = (u8)shaking;
    REG_BG1HOFS = shaking < 0 ? 0xff : 0;
}

static void sky(void)
{
    u16 i;
    for (i = 0; i < COUNT(stars); i++) {
        u16 r = rnd();
        stars[i] = r % 11 == 0 ? (r & 0x800 ? T_STAR : T_STARS) | 0x800 : 0;
    }
    dmaCopyVram((u8 *)stars, VRAM_BG2, sizeof(stars));
    for (i = 0; i < COUNT(stars); i++) stars[i] = 0;
    for (i = 0; i < 14; i++) {
        u16 at = (rnd_below(15) << 6) + (rnd_below(15) << 1), t = i & 1 ? T_ROCK : T_DUST;
        stars[at] = t | 0x400;
        stars[at + 1] = (t + 1) | 0x400;
        stars[at + 32] = (t + 2) | 0x400;
        stars[at + 33] = (t + 3) | 0x400;
    }
    dmaCopyVram((u8 *)stars, VRAM_BG1, sizeof(stars));
    dmaCopyVram((u8 *)stars, VRAM_BG1 + 0x400, sizeof(stars));
}

static void hud(void)
{
    static u32 last_points;
    static u8 last[4];
    u8 now[4], i;
    if (last_points != points) {
        last_points = points;
        text_number(1, 1, 1, points, 8);
    }
    now[0] = ship.lives;
    now[1] = ship.bombs;
    now[2] = ship.shield;
    now[3] = ship.power;
    for (i = 0; i < 4; i++)
        if (now[i] != last[i]) {
            last[i] = now[i];
            text_at(12 + i * 5, 1, 0, i == 0 ? "S" : i == 1 ? "B" : i == 2 ? "D" : "P");
            text_number(13 + i * 5, 1, 2, now[i], 1);
        }
    if (boss.on && (game_tick & 7) == 0) {
        s16 left = boss.hp * 5 / (65 + 22 * field.level);
        for (i = 0; i < 20; i++) text_at(6 + i, 3, 3, i < left ? "=" : " ");
    }
}

static void begin(void)
{
    seed = 0xbee5;
    points = 0;
    field.level = 0;
    field.beaten = 0;
    field.bombing = 0;
    ship.lives = 4;
    ship.bombs = 2;
    waves.kills = 0;
    ship_start();
    foes_clear();
    waves_start();
    text_clear();
    phase = FIGHT;
    phase_time = 0;
}

void draw(void)
{
    static const u16 look[FOE_KINDS] = { 0, S_MOTH, S_DART, S_ORB, S_WASP, S_POD };
    static const u16 shot_look[5] = { 0, S_SHOT, S_SPREAD, S_SPREAD, S_SPREAD };
    u8 i;
    if (phase != INTRO && !(ship.safe & 2) && phase != LOST) {
        u16 t = S_SHIP;
        if (ship.tilt > 3 || ship.tilt < -3) t = S_SHIP_BANK;
        sprite(ship.x >> FP, ship.y >> FP, t, ATTR(0, 2) | (ship.tilt < 0 ? FLIP_X : 0), 1);
        if (game_tick & 2) sprite((ship.x >> FP) + 4, (ship.y >> FP) + 15, S_FLAME, ATTR(0, 2), 0);
    }
    for (i = 0; i < SHOTS; i++)
        if (shot_kind[i]) sprite(shot_x[i] >> FP, shot_y[i] >> FP, shot_look[shot_kind[i]], ATTR(0, 2), 0);
    for (i = 0; i < EMBERS; i++)
        if (ember_life[i]) sprite((ember_x[i] >> FP) - 4, (ember_y[i] >> FP) - 4, S_EMBER, ATTR(1, 3), 0);
    for (i = 0; i < FOES; i++)
        if (foes[i].kind) sprite(foes[i].x >> FP, foes[i].y >> FP, look[foes[i].kind], ATTR(foes[i].flash ? 0 : 1, 2), 1);
    if (boss.on) {
        s16 x = boss.x >> FP, y = boss.y >> FP;
        u8 a = ATTR(boss.flash > 2 ? 0 : 1, 2);
        sprite(x - 8, y - 8, S_CORE, a, 1);
        sprite(x - 24, y - 16, S_HULL_A, a, 1);
        sprite(x + 8, y - 16, S_HULL_A, a | FLIP_X, 1);
        sprite(x - 24, y, S_HULL_B, a, 1);
        sprite(x + 8, y, S_HULL_B, a | FLIP_X, 1);
    }
    for (i = 0; i < COUNT(fires); i++)
        if (fires[i].age) {
            sprite(fires[i].x >> FP, (fires[i].y >> FP) - (fires[i].age >> 2), S_BOOM, ATTR(1, 3) | (fires[i].age & 4 ? FLIP_X : 0), 1);
            if (fires[i].big) sprite((fires[i].x >> FP) + 9, (fires[i].y >> FP) + 7, S_BOOM, ATTR(1, 3) | FLIP_Y, 1);
        }
    for (i = 0; i < COUNT(drops); i++)
        if (drops[i].on) sprite((drops[i].x >> FP) - 4, (drops[i].y >> FP) - 4, S_DROP, ATTR(1, 3), 0);
    sprites_end();
}

static void tick(void)
{
    phase_time++;
    switch (phase) {
    case INTRO:
        text_at(11, 8, 3, "EMBERLINE");
        text_at(10, 16, phase_time & 16 ? 0 : 1, "PRESS START");
        if (pressed & KEY_START) begin();
        break;
    case FIGHT:
        if (pressed & KEY_START) {
            phase = PAUSED;
            text_at(13, 12, 1, "PAUSED");
            break;
        }
        ship_tick();
        shots_tick();
        waves_tick();
        foes_tick();
        boss_tick();
        embers_tick();
        drops_tick();
        fires_tick();
        hud();
        if (phase != FIGHT) phase_time = 0;
        break;
    case PAUSED:
        if (pressed & KEY_START) {
            phase = FIGHT;
            text_at(13, 12, 1, "      ");
        }
        break;
    case LOST:
    case WON:
        fires_tick();
        if (phase_time == 1) {
            text_at(11, 10, phase == WON ? 2 : 3, phase == WON ? "YOU MADE IT" : "BURNED OUT");
            text_format(8, 13, 0, "FOES %u  STAGE %d", waves.kills, field.level + 1);
            text_format(8, 15, 0, "BEST %l", best);
        }
        if (phase_time > 120) {
            foes_clear();
            text_clear();
            phase = INTRO;
        }
        break;
    }
}

int main(void)
{
    kit_video();
    seed = 0x51ab;
    sky();
    nmiSet(blank);
    setScreenOn();
    for (;;) {
        kit_frame();
        tick();
        draw();
        if (phase != PAUSED) scroll--;
        shaking = field.shake ? (game_tick & 1 ? field.shake : -(s8)field.shake) : 0;
        game_tick++;
    }
    return 0;
}
