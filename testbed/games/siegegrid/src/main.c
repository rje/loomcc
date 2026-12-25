/* Siegegrid: two armies on a small map. */
#include "siege.h"

static u16 map[32 * 32];

static void map_make(void)
{
    static const u16 look[6] = { T_GRASS, T_TREE, T_WATER, T_WALL, T_FLOOR, T_HILL };
    u8 c;
    for (c = 0; c < CELLS; c++) {
        u16 t = look[terrain[c]] | 0x400;
        u16 *p = &map[((c & 0xf0) << 2) + ((c & 15) << 1)];
        p[0] = t++;
        p[1] = t++;
        p[32] = t++;
        p[33] = t;
    }
    game.map = H;
}

/* A row of the map in each tick. */
static void map_show(void)
{
    if (!game.map) return;
    game.map--;
    copy_later(&map[(u16)game.map << 6], VRAM_BG1 + ((u16)game.map << 6), 128, 0);
}

static void phase(u8 p)
{
    game.phase = p;
    game.time = 0;
    game.shown = 0;
}

static void cursor_move(void)
{
    u8 x = game.cursor & 15, y = game.cursor >> 4;
    if (kit_repeat(KEY_LEFT) && x) x--;
    if (kit_repeat(KEY_RIGHT) && x < W - 1) x++;
    if (kit_repeat(KEY_UP) && y) y--;
    if (kit_repeat(KEY_DOWN) && y < H - 1) y++;
    if (CELL(x, y) != game.cursor || !game.shown) {
        u8 i;
        game.cursor = CELL(x, y);
        game.shown = 1;
        i = unit_at(game.cursor);
        text_at(1, 26, 0, "                              ");
        if (i != NOWHERE)
            text_format(1, 26, units[i].team ? 3 : 1, "%s LEVEL %d  HP %d/%d %s", kinds[units[i].kind].name, units[i].level, units[i].hp, kinds[units[i].kind].hp, units[i].done ? "DONE" : "");
    }
}

static void go(u8 who, u8 cell)
{
    struct event *e = event_new(MOVE, who);
    path_to(cell, e->u.move.path, sizeof e->u.move.path);
}

static void hit(u8 who, u8 whom, u8 from)
{
    u8 was = units[who].cell;
    struct event *e = event_new(HIT, who);
    s8 loss, back;
    u16 far;
    units[who].cell = from;
    loss = strike(who, whom);
    e->u.hit.whom = whom;
    e->u.hit.loss = loss;
    e->u.hit.kills = 0;
    far = cells_apart(from, units[whom].cell);
    if (units[whom].hp > loss && far >= kinds[units[whom].kind].near && far <= kinds[units[whom].kind].far) {
        back = strike(whom, who);
        e = event_new(HIT, whom);
        e->u.hit.whom = who;
        e->u.hit.loss = (back + 1) / 2;
        e->u.hit.kills = 0;
    }
    units[who].cell = was;
}

static void turn_end(void)
{
    u8 i;
    for (i = 0; i < UNITS; i++) {
        struct unit *u = &units[i];
        /* Who did nothing rests. */
        if (u->hp > 0 && u->team == game.team && !u->done && u->hp < kinds[u->kind].hp && events.count < 5) event_new(HEAL, i)->u.heal.amount = 3 + u->level;
        u->done = 0;
    }
    game.team ^= 1;
    if (!game.team) game.turn++;
    game.thinking = 6;
    event_new(CRY, game.team ? 6 : 0);
    phase(SHOW);
}

/* The next foe in reach, from one on. */
static u8 target_after(u8 who, u8 from)
{
    u8 k, i = from;
    const struct kind_info *info = &kinds[units[who].kind];
    for (k = 0; k < UNITS; k++) {
        u16 d;
        if (++i >= UNITS) i = 0;
        if (units[i].hp <= 0 || units[i].team == units[who].team) continue;
        d = cells_apart(units[who].cell, units[i].cell);
        if (d >= info->near && d <= info->far) return i;
    }
    return NOWHERE;
}

static u8 all_done(void)
{
    u8 i;
    for (i = 0; i < 6; i++)
        if (units[i].hp > 0 && !units[i].done) return 0;
    return 1;
}

static void title(void)
{
    static const char *const levels[3] = { "SQUIRE", "CAPTAIN", "MARSHAL" };
    u8 i;
    if (game.time == 1) {
        text_clear();
        text_box(6, 5, 20, 5);
        text_at(11, 7, 1, "SIEGEGRID");
    }
    if (kit_repeat(KEY_DOWN)) game.level = (game.level + 1) % 3;
    if (kit_repeat(KEY_UP)) game.level = (game.level + 2) % 3;
    for (i = 0; i < 3; i++) text_format(12, 13 + i * 2, i == game.level, "%c%s", i == game.level ? '>' : ' ', levels[i]);
    if (pressed & KEY_START) {
        seed = 0x1d5b + game.time * 77;
        war_start();
        map_make();
        text_clear();
        event_new(CRY, 0);
        phase(SHOW);
    }
}

static void choose(void)
{
    u8 i;
    cursor_move();
    if (pressed & KEY_START) {
        turn_end();
        return;
    }
    if (pressed & KEY_A) {
        i = unit_at(game.cursor);
        if (i < 6 && !units[i].done) {
            game.chosen = i;
            game.from = units[i].cell;
            reach(i);
            phase(GO);
        }
    }
}

static void go_there(void)
{
    cursor_move();
    if (pressed & KEY_B) {
        phase(CHOOSE);
        return;
    }
    if ((pressed & KEY_A) && can_stop(game.chosen, game.cursor)) {
        go(game.chosen, game.cursor);
        game.target = NOWHERE;
        phase(STRIKE);
    }
}

static void choose_target(void)
{
    struct unit *u = &units[game.chosen];
    if (events_tick()) return;
    if (game.target == NOWHERE) game.target = target_after(game.chosen, UNITS - 1);
    if (game.target == NOWHERE || (pressed & KEY_B)) {
        u->done = 1;
        goto done;
    }
    if (pressed & (KEY_LEFT | KEY_RIGHT | KEY_UP | KEY_DOWN)) game.target = target_after(game.chosen, game.target);
    if (pressed & KEY_A) {
        u->done = 1;
        hit(game.chosen, game.target, u->cell);
        goto done;
    }
    return;
done:
    game.target = NOWHERE;
    phase(SHOW);
}

static void enemy(void)
{
    u8 who = game.thinking;
    if (events_tick()) return;
    if (!alive(0) || !alive(1)) {
        phase(SHOW);
        return;
    }
    while (who < UNITS && units[who].hp <= 0) who++;
    if (who >= UNITS) {
        turn_end();
        return;
    }
    think(who);
    if (plan.best.cell != units[who].cell) go(who, plan.best.cell);
    if (plan.best.target != NOWHERE) hit(who, plan.best.target, plan.best.cell);
    units[who].done = 1;
    game.thinking = who + 1;
}

static void tick(void)
{
    game.time++;
    switch (game.phase) {
    case TITLE: title(); break;
    case CHOOSE: choose(); break;
    case GO: go_there(); break;
    case STRIKE: choose_target(); break;
    case ENEMY: enemy(); break;
    case SHOW:
        if (events_tick()) break;
        if (!alive(0) || !alive(1)) {
            game.winner = alive(0) ? 0 : 1;
            phase(OVER);
        } else if (game.team) phase(ENEMY);
        else if (all_done()) turn_end();
        else phase(CHOOSE);
        break;
    case OVER:
        if (game.time == 1) {
            text_box(7, 9, 18, 5);
            text_at(9, 11, game.winner ? 3 : 1, game.winner ? "THE FIELD IS LOST" + 4 : "VICTORY");
        }
        if (game.time > 20 && (pressed & KEY_START)) phase(TITLE);
        break;
    }
}

static void draw(void)
{
    u8 i, c;
    if (game.phase == TITLE) return;
    sprite((game.cursor & 15) << 4, game.cursor & 0xf0, S_CURSOR, ATTR(2, 3), 1);
    if (game.phase == STRIKE && game.target != NOWHERE) sprite(units[game.target].x, units[game.target].y, S_CURSOR, ATTR(1, 3), 1);
    for (i = 0; i < UNITS; i++) {
        const struct unit *u = &units[i];
        s16 x = u->x;
        if (u->hp <= 0 && !u->shake) continue;
        if (u->shake & 2) x += 2;
        if (u->shake > 8) sprite(u->x, u->y, S_BANG, ATTR(2, 3), 1);
        sprite(x, u->y, kinds[u->kind].tile, ATTR(u->done ? 3 : u->team, 2) | (u->team ? FLIP_X : 0), 1);
        if (u->hp > 0 && u->hp * 3 < kinds[u->kind].hp) sprite(x + 8, u->y - 4, S_HEART, ATTR(2, 3), 0);
    }
    if (game.phase == GO)
        for (c = 0; c < CELLS; c++)
            if (costs[c] <= (u8)kinds[units[game.chosen].kind].steps) sprite(((c & 15) << 4) + 4, (c & 0xf0) + 4, S_REACH, ATTR(2, 1), 0);
}

int main(void)
{
    kit_video();
    bgSetDisable(1);
    phase(TITLE);
    game.level = 1;
    setScreenOn();
    while (1) {
        kit_frame();
        tick();
        map_show();
        all_units();
        draw();
        sprites_end();
        game_tick++;
    }
    return 0;
}
