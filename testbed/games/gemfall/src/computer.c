/* The opponent: tries every column and turn, a few in each tick. */
#include "gemfall.h"

struct plan plan;

static s16 value_of(const struct board *b, u8 depth)
{
    u8 marks[ROWS];
    u8 n = find_marks(b, marks), c;
    s16 v = 0;
    if (n && depth) {
        struct board after = *b;
        remove_marked(&after, marks);
        /* What falls may clear more. */
        return n * 12 * (3 - depth) + value_of(&after, depth - 1);
    }
    for (c = 0; c < COLS; c++) {
        u8 h = height(b, c);
        v -= h * h >> 1;
        if (h) {
            u8 g = group(b, ROWS - h, c);
            v += g > 1 ? g * 2 : 0;
        }
        if (c) v -= ABS(h - height(b, c - 1));
    }
    if (b->cell[2][2]) v -= 500;
    return v;
}

void think(struct side *s)
{
    u8 tries = 1 + (stage >> 1);
    if (s->step != FALLING) {
        plan.at = plan.ready = 0;
        plan.value = -32000;
        return;
    }
    while (tries-- && plan.at < COLS * 3) {
        struct trio t = s->now;
        u8 turns = plan.at % 3, i;
        struct board b;
        s16 v;
        t.col = plan.at / 3;
        for (i = 0; i < turns; i++) {
            u8 g = t.gem[2];
            t.gem[2] = t.gem[1];
            t.gem[1] = t.gem[0];
            t.gem[0] = g;
        }
        b = dropped(s->board, t);
        v = value_of(&b, 2) - ABS((s8)t.col - 2) + (rnd() & 3);
        plan.looked++;
        if (v > plan.value) {
            plan.value = v;
            plan.col = t.col;
            plan.turns = turns;
        }
        if (++plan.at == COLS * 3) plan.ready = 1;
    }
}

u16 computer_keys(struct side *s)
{
    if (s->step != FALLING || !plan.ready) return 0;
    if (plan.turns) {
        if (game_tick & 3) return 0;
        plan.turns--;
        return KEY_A;
    }
    if (s->now.col != plan.col) return (game_tick & 3) ? 0 : s->now.col < plan.col ? KEY_RIGHT : KEY_LEFT;
    return stage > 1 ? KEY_DOWN : 0;
}
