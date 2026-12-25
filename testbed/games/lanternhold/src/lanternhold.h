#ifndef LANTERNHOLD_H
#define LANTERNHOLD_H
#include "kit/kit.h"
#include "art.h"

#define ROOMS 6
#define ROOM_W 16
#define ROOM_H 14

enum mode { TITLE, WALK, TALK, MENU, FIGHT, LOST, WON };
enum flag { MET = 1, SWORD = 2, KEY = 4, OPEN = 8, HERBS = 16, KNIGHT = 32, KING = 64, COIN = 128, RING = 256 };
enum item { NOTHING_YET, HERB, TONIC, FLASK, IRON_KEY, OLD_SWORD, EMBER_RING, ITEMS };
enum status { POISON = 1, GUARD = 2, WEAK = 4 };

struct hero {
    u32 xp;
    s16 hp, hp_max;
    s16 mp, mp_max;
    u8 level, power, armour, speed;
    u8 magic, status, weapon, spare;
};

struct foe {
    s16 hp, hp_max;
    u8 kind, status;
    u8 rage, spare;
};

struct place {
    s16 x, y;      /* pixels */
    u8 room, dir;
    u8 left, frame; /* pixels to go in this step */
};

struct act { u8 who, what, with, speed; };

struct fight {
    struct act acts[3];
    u8 count, at;
    u8 turn, cursor, picking, item_at;
    u16 rounds;
    u8 stage, timer, shown, boss;
};

struct talk {
    u8 script, line;
    u8 chars, wait;
    u8 answer, asking;
};

struct menu { u8 cursor, who, top, open; };

struct save {
    u32 sum;
    u32 gold;
    struct hero party[2];
    struct place place;
    u16 flags;
    u8 bag[ITEMS];
    u8 mark;
};

struct item_info {
    const char *name;
    u16 price;
    u8 (*use)(struct hero *);
};

extern struct hero party[2];
extern struct foe foe;
extern struct fight fight;
extern struct place place;
extern struct talk talk;
extern struct menu menu;
extern u8 bag[ITEMS];
extern u32 gold;
extern u16 flags, steps, mode_time;
extern u8 mode, saved;
extern const char *const rooms[ROOMS][ROOM_H];
extern const struct item_info items[ITEMS];
extern const char *const hero_names[2];

char cell(u8 room, s8 x, s8 y);
void room_draw(void);
void say(u8 script);
void talk_tick(void);
void give(u8 item, u8 n);

void hero_start(struct hero *h, u8 who);
u8 hero_learn(struct hero *h, u32 xp);
u32 xp_for(u8 level);
void fight_start(u8 kind);
void fight_tick(void);
void fight_draw(void);
void party_line(void);

void game_save(void);
u8 game_load(void);
void mode_set(u8 m);
#endif
