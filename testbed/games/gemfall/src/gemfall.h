#ifndef GEMFALL_H
#define GEMFALL_H
#include "kit/kit.h"
#include "art.h"

#define ROWS 13 /* row 0 is above the well */
#define COLS 6
#define ROCK 6

enum mode { TITLE, DUEL, ROUND_OVER, MATCH_OVER };
enum step { FALLING, MARKED, DROPPING, SENDING, STUCK };

struct board {
    u8 cell[ROWS][COLS];
};

struct trio {
    u8 gem[3];
    u8 col;
};

struct side { /* 32-bit fields go where every compiler puts them */
    u32 score;
    struct board board;
    struct trio now, next;
    s16 fall;        /* the top gem, in pixels */
    u16 cleared;
    u8 step, timer;
    u8 chain, best_chain;
    u8 rocks, pace;  /* rocks on their way here */
    u8 marks[ROWS];  /* a bit for each column */
    u8 lost, pad0, pad1;
};

struct plan { /* what the computer thinks */
    s16 value;
    u8 col, turns;
    u8 at, ready;
    u16 looked;
};

extern struct side sides[2];
extern struct plan plan;
extern u8 stage, wins[2], mode;
extern u16 mode_time;
extern u32 best;

u8 tallest(const struct board *b);
u8 height(const struct board *b, u8 col);
struct board dropped(struct board b, struct trio t);
u8 find_marks(const struct board *b, u8 marks[ROWS]);
u8 remove_marked(struct board *b, const u8 marks[ROWS]);
u8 group(const struct board *b, s8 row, s8 col);
void side_start(struct side *s);
void side_tick(struct side *s, struct side *other, u16 keys, u16 down);
void think(struct side *s);
u16 computer_keys(struct side *s);
void board_draw(u8 which);
void draw(void);
#endif
