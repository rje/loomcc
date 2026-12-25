#ifndef MOSSRUN_H
#define MOSSRUN_H
#include "kit/kit.h"
#include "art.h"

#define LEVEL_W 128
#define LEVEL_H 14
#define SHIFT 8 /* positions are 24.8 fixed point */

enum cell { AIR, GRASS, DIRT, STONE, SPIKES, LADDER, CRATE, COIN, FLAG, DOOR, CELLS };
enum { SOLID = 1, DEADLY = 2, CLIMB = 4, TAKE = 8 };
enum enemy_kind { NONE, SLUG, FROG, BAT, GEM };
enum mode { TITLE, PLAY, DYING, CLEARED, OVER };

struct body {
    s32 x, y;
    s16 vx, vy;
    u8 w, h;
    u8 grounded, facing;
};

struct player {
    struct body b;
    u8 climbing, coyote, jump_buffer, hurt;
    u8 lives, frame;
    s16 checkpoint;
};

struct enemy {
    struct body b;
    s16 home;
    u8 kind, timer;
    u8 hp, phase;
    u16 seen;
};

struct spark {
    s16 x, y;
    s8 vx, vy;
    u8 life, kind;
};

struct score {
    u32 points;
    char name[4];
};

extern struct player player;
extern struct enemy enemies[12];
extern struct spark sparks[16];
extern struct score table[5];
extern u8 level[LEVEL_H][LEVEL_W];
extern s16 camera;
extern u32 points;
extern u16 coins, time_left;
extern u8 mode, stage;
extern u16 mode_time;

void level_make(u8 n);
void level_draw_all(void);
void level_scroll(void);
void level_set(u8 cx, u8 cy, u8 cell);
u8 cell_at(s16 x, s16 y);
u8 flags_at(s16 x, s16 y);
void spawn(u8 kind, s16 x, s16 y);

u8 move(struct body *b);
void player_start(s16 x);
void player_tick(void);
void enemies_tick(void);
void burst(s16 x, s16 y, u8 n, u8 kind);
void sparks_tick(void);
void hurt_player(void);
void draw(void);
u8 score_enter(u32 v, const char *name);
#endif
