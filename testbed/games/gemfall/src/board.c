/* The rules. */
#include "gemfall.h"

u8 height(const struct board *b, u8 col)
{
    u8 r = 0;
    while (r < ROWS && !b->cell[r][col]) r++;
    return ROWS - r;
}

u8 tallest(const struct board *b)
{
    u8 c, h = 0;
    for (c = 0; c < COLS; c++) {
        u8 x = height(b, c);
        if (x > h) h = x;
    }
    return h;
}

/* The board after a trio has landed. */
struct board dropped(struct board b, struct trio t)
{
    s8 row = ROWS - 1 - height(&b, t.col);
    s8 i;
    for (i = 2; i >= 0 && row >= 0; i--, row--) b.cell[row][t.col] = t.gem[i];
    return b;
}

static const s8 step_row[4] = { 0, 1, 1, 1 };
static const s8 step_col[4] = { 1, 0, 1, -1 };

/* Marks every row of three or more in four directions; how many gems. */
u8 find_marks(const struct board *b, u8 marks[ROWS])
{
    s8 r, c;
    u8 d, n = 0;
    for (r = 0; r < ROWS; r++) marks[r] = 0;
    for (r = 0; r < ROWS; r++)
        for (c = 0; c < COLS; c++) {
            u8 gem = b->cell[r][c];
            if (!gem || gem == ROCK) continue;
            for (d = 0; d < 4; d++) {
                s8 dr = step_row[d], dc = step_col[d];
                s8 rr = r + dr, cc = c + dc;
                u8 len = 1;
                while (rr < ROWS && cc >= 0 && cc < COLS && b->cell[rr][cc] == gem) {
                    len++;
                    rr += dr;
                    cc += dc;
                }
                if (len < 3) continue;
                while (len--) {
                    rr -= dr;
                    cc -= dc;
                    marks[rr] |= 1 << cc;
                }
            }
        }
    /* Rocks go with what is cleared beside them. */
    for (r = 0; r < ROWS; r++) {
        u8 m = marks[r], near = (m << 1 | m >> 1) & 63;
        if (r) near |= marks[r - 1];
        if (r + 1 < ROWS) near |= marks[r + 1];
        for (c = 0; c < COLS; c++) {
            if (near >> c & 1 && b->cell[r][c] == ROCK && !(m >> c & 1)) marks[r] |= 1 << c;
            if (m >> c & 1) n++;
        }
    }
    return n;
}

/* Takes the marked ones away and lets the others fall; whether any fell. */
u8 remove_marked(struct board *b, const u8 marks[ROWS])
{
    u8 c, fell = 0;
    for (c = 0; c < COLS; c++) {
        u8 to = ROWS, from = ROWS;
        while (from--) {
            u8 gem = b->cell[from][c];
            if (!gem || marks[from] & 1 << c) continue;
            if (--to != from) fell = 1;
            b->cell[to][c] = gem;
        }
        while (to--) b->cell[to][c] = 0;
    }
    return fell;
}

static u8 seen[ROWS];

static u8 flood(const struct board *b, s8 row, s8 col, u8 gem)
{
    if (row < 0 || row >= ROWS || col < 0 || col >= COLS) return 0;
    if (b->cell[row][col] != gem || seen[row] >> col & 1) return 0;
    seen[row] |= 1 << col;
    return 1 + flood(b, row - 1, col, gem) + flood(b, row + 1, col, gem) + flood(b, row, col - 1, gem) + flood(b, row, col + 1, gem);
}

/* How many gems of one colour hang together there. */
u8 group(const struct board *b, s8 row, s8 col)
{
    u8 i;
    if (row >= ROWS || !b->cell[row][col]) return 0;
    for (i = 0; i < ROWS; i++) seen[i] = 0;
    return flood(b, row, col, b->cell[row][col]);
}

static struct trio deal(void)
{
    struct trio t;
    u8 i, kinds = stage >= 3 ? 5 : 4;
    for (i = 0; i < 3; i++) t.gem[i] = 1 + rnd_below(kinds);
    t.col = 2;
    return t;
}

void side_start(struct side *s)
{
    static const struct side fresh = { .step = FALLING, .fall = -32, .pace = 40 };
    *s = fresh;
    s->now = deal();
    s->next = deal();
    s->pace -= stage * 4;
}

static void next_trio(struct side *s)
{
    s->now = s->next;
    s->next = deal();
    s->fall = -32;
    s->chain = 0;
    s->step = FALLING;
    if (s->pace > 6 && (s->cleared & 7) == 7) s->pace--;
    if (s->board.cell[1][2]) {
        s->step = STUCK;
        s->lost = 1;
    }
}

static void rotate(struct trio *t, u8 back)
{
    u8 end = back ? 0 : 2; /* as an index this is an internal error in 816-tcc */
    u8 g = t->gem[end];
    if (back) {
        t->gem[0] = t->gem[1];
        t->gem[1] = t->gem[2];
        t->gem[2] = g;
    } else {
        t->gem[2] = t->gem[1];
        t->gem[1] = t->gem[0];
        t->gem[0] = g;
    }
}

static void rocks_land(struct side *s)
{
    u8 n = s->rocks > COLS ? COLS : s->rocks;
    s->rocks -= n;
    while (n--) {
        u8 c = rnd_below(COLS), h = height(&s->board, c);
        if (h < ROWS) s->board.cell[ROWS - 1 - h][c] = ROCK;
    }
}

void side_tick(struct side *s, struct side *other, u16 keys, u16 down)
{
    switch (s->step) {
    case FALLING: {
        s16 floor = (ROWS - 1 - height(&s->board, s->now.col)) * 16 - 48;
        s8 move = 0;
        if (down & KEY_A) rotate(&s->now, 0);
        if (down & KEY_L) rotate(&s->now, 1);
        if (down & KEY_LEFT) move = -1;
        else if (down & KEY_RIGHT) move = 1;
        if (move && (u8)(s->now.col + move) < COLS && s->fall <= (ROWS - 1 - height(&s->board, s->now.col + move)) * 16 - 48)
            s->now.col += move;
        s->fall += keys & KEY_DOWN ? 6 : 1 + (s->pace < 24);
        if (s->fall >= floor) {
            s->board = dropped(s->board, s->now);
            s->score += 3;
            s->step = SENDING;
            if (find_marks(&s->board, s->marks)) s->step = MARKED;
            s->timer = 0;
        }
        break;
    }
    case MARKED:
        if (++s->timer < 18) break;
        {
            u8 n = find_marks(&s->board, s->marks);
            s->chain++;
            if (s->chain > s->best_chain) s->best_chain = s->chain;
            s->cleared += n;
            s->score += (u32)n * n * 10 * s->chain;
            other->rocks += (n - 3) / 2 + (s->chain - 1) * 3;
            if (s->rocks) s->rocks -= MIN(s->rocks, s->chain);
            remove_marked(&s->board, s->marks);
        }
        s->timer = 0;
        s->step = DROPPING;
        break;
    case DROPPING:
        if (++s->timer < 8) break;
        s->timer = 0;
        s->step = find_marks(&s->board, s->marks) ? MARKED : SENDING;
        break;
    case SENDING:
        if (s->rocks && !s->chain) rocks_land(s);
        next_trio(s);
        break;
    }
    if (s->score > best) best = s->score;
}
