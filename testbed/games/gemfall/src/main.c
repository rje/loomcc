/* Gemfall: a duel with the computer. */
#include "gemfall.h"

struct side sides[2];
u8 stage, wins[2], mode;
u16 mode_time;
u32 best;

static u16 map[32 * 32];
static u8 shown[2][ROWS][COLS];
static const u8 left_edge[2] = { 1, 9 }; /* in cells of 16 pixels */
static const u16 gem_tile[7] = { T_WELL, T_RUBY, T_TOPAZ, T_EMERALD, T_SAPPHIRE, T_AMETHYST, T_ROCK };

static void put_cell(u8 x, u8 y, u16 tile)
{
    u16 *p = &map[((u16)y << 6) + (x << 1)];
    p[0] = tile;
    p[1] = tile + 1;
    p[32] = tile + 2;
    p[33] = tile + 3;
}

/* Draws the cells that changed, some rows in each tick. */
void board_draw(u8 which)
{
    struct side *s = &sides[which];
    u8 r, c, rows = 0;
    for (r = 1; r < ROWS && rows < 2; r++) {
        u8 dirty = 0;
        for (c = 0; c < COLS; c++) {
            u8 g = s->board.cell[r][c];
            if (g && s->step == MARKED && (s->timer & 4) && s->marks[r] >> c & 1) g = 0;
            if (shown[which][r][c] == g) continue;
            shown[which][r][c] = g;
            put_cell(left_edge[which] + c, r, gem_tile[g] | (g == 0 || g == ROCK ? 0x800 : 0x400));
            dirty = 1;
        }
        if (dirty) {
            u16 at = ((u16)r << 6) + left_edge[which] * 2;
            copy_later(&map[at], VRAM_BG1 + at, COLS * 4, 0);
            copy_later(&map[at + 32], VRAM_BG1 + at + 32, COLS * 4, 0);
            rows++;
        }
    }
}

static void screen_make(void)
{
    u8 x, y, i;
    for (y = 0; y < 16; y++)
        for (x = 0; x < 16; x++) put_cell(x, y, T_WALL | 0x800);
    for (i = 0; i < 2; i++)
        for (y = 1; y < ROWS; y++)
            for (x = 0; x < COLS; x++) {
                put_cell(left_edge[i] + x, y, T_WELL | 0x800);
                shown[i][y][x] = 0;
            }
    dmaCopyVram((u8 *)map, VRAM_BG1, sizeof(map));
}

void draw(void)
{
    static const u16 look[6] = { 0, S_RUBY, S_TOPAZ, S_EMERALD, S_SAPPHIRE, S_AMETHYST };
    u8 i, k;
    for (i = 0; mode == DUEL && i < 2; i++) {
        const struct side *s = &sides[i];
        s16 x = left_edge[i] * 16;
        if (s->step == FALLING)
            for (k = 0; k < 3; k++) {
                s16 y = s->fall + k * 16 + 16;
                if (y > 0) sprite(x + s->now.col * 16, y, look[s->now.gem[k]], ATTR(0, 2), 1);
            }
        for (k = 0; k < 3; k++) sprite(112, 32 + i * 80 + k * 16, look[s->next.gem[k]], ATTR(0, 2), 1);
        if (s->step == MARKED && s->chain) sprite(x + 40, 16 + s->timer, S_FLASH, ATTR(1, 3), 1);
    }
    sprites_end();
}

static void duel_start(void)
{
    u8 i;
    for (i = 0; i < 2; i++) side_start(&sides[i]);
    plan.at = plan.ready = 0;
    plan.value = -32000;
    text_clear();
    text_at(3, 27, 1, "YOU");
    text_at(19, 27, 3, "CPU");
    mode = DUEL;
    mode_time = 0;
}

static void hud(void)
{
    static u32 last[2];
    u8 i;
    for (i = 0; i < 2; i++)
        if (last[i] != sides[i].score || mode_time == 1) {
            last[i] = sides[i].score;
            text_number(7 + i * 16, 27, i ? 3 : 1, last[i], 6);
        }
}

static void title(void)
{
    static const char *const names[] = { "CALM", "BRISK", "SHARP", "CRUEL" };
    u8 i;
    if (mode_time == 1) {
        text_box(8, 5, 16, 5);
        text_at(12, 7, 1, "GEMFALL");
        text_format(9, 22, 2, "BEST %l", best);
    }
    if (kit_repeat(KEY_DOWN | KEY_RIGHT)) stage = (stage + 1) & 3;
    if (kit_repeat(KEY_UP | KEY_LEFT)) stage = (stage - 1) & 3;
    for (i = 0; i < 4; i++) text_format(12, 13 + i * 2, i == stage ? 1 : 0, "%c %s", i == stage ? '>' : ' ', names[i]);
    if (pressed & KEY_START) {
        seed = 0x6e31 + mode_time;
        wins[0] = wins[1] = 0;
        duel_start();
    }
}

static void tick(void)
{
    u16 keys;
    static u16 before;
    mode_time++;
    switch (mode) {
    case TITLE:
        title();
        break;
    case DUEL:
        think(&sides[1]);
        keys = computer_keys(&sides[1]);
        side_tick(&sides[0], &sides[1], pad, pressed);
        side_tick(&sides[1], &sides[0], keys, keys & ~before);
        before = keys;
        hud();
        if (sides[0].lost || sides[1].lost) {
            u8 winner = sides[0].lost ? 1 : 0;
            wins[winner]++;
            mode = wins[winner] == 2 ? MATCH_OVER : ROUND_OVER;
            mode_time = 0;
            text_box(6, 10, 20, 7);
            text_format(9, 12, winner ? 3 : 1, "%s", winner ? "CPU TAKES IT" : "YOU TAKE IT");
            text_format(9, 14, 0, "%d - %d  CHAIN %d", wins[0], wins[1], sides[0].best_chain);
        }
        break;
    case ROUND_OVER:
        if (mode_time > 100 || (mode_time > 20 && (pressed & KEY_START))) duel_start();
        break;
    case MATCH_OVER:
        if (mode_time > 30 && (pressed & KEY_START)) {
            u8 r, c, i;
            for (i = 0; i < 2; i++)
                for (r = 0; r < ROWS; r++)
                    for (c = 0; c < COLS; c++) sides[i].board.cell[r][c] = 0;
            text_clear();
            mode = TITLE;
            mode_time = 0;
        }
        break;
    }
}

int main(void)
{
    kit_video();
    bgSetDisable(1);
    screen_make();
    setScreenOn();
    while (1) {
        kit_frame();
        tick();
        board_draw(game_tick & 1); /* both would not fit in vertical blanking */
        draw();
        game_tick++;
    }
    return 0;
}
