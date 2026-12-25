/* For record.py: how far the quest has come. */
#include "lanternhold.h"

static unsigned short far[ROOMS][ROOM_H][ROOM_W];

/* Steps from the player to the nearest cell next to one marked c in a room. */
static int steps_to(int room, char c)
{
    static int queue[ROOMS * ROOM_H * ROOM_W];
    int head = 0, tail = 0, r, x, y;
    for (r = 0; r < ROOMS; r++)
        for (y = 0; y < ROOM_H; y++)
            for (x = 0; x < ROOM_W; x++) far[r][y][x] = 9999;
    for (y = 0; y < ROOM_H; y++)
        for (x = 0; x < ROOM_W; x++)
            if (cell(room, x, y) == c) {
                far[room][y][x] = 0;
                queue[tail++] = room * 256 + y * 16 + x;
            }
    while (head < tail) {
        static const int dx[4] = { 1, -1, 0, 0 }, dy[4] = { 0, 0, 1, -1 };
        int at = queue[head++], d;
        for (d = 0; d < 4; d++) {
            r = at >> 8, y = (at >> 4 & 15) + dy[d], x = (at & 15) + dx[d];
            if (x < 0) x = 15, r--;
            if (x > 15) x = 0, r++;
            if (y < 0) y = ROOM_H - 1, r -= 3;
            if (y >= ROOM_H) y = 0, r += 3;
            if (r < 0 || r >= ROOMS) continue;
            c = cell(r, x, y);
            if ((c != '.' && c != ',') || far[r][y][x] != 9999) continue;
            far[r][y][x] = far[at >> 8][at >> 4 & 15][at & 15] + 1;
            queue[tail++] = r * 256 + y * 16 + x;
        }
    }
    x = place.x >> 4, y = place.y >> 4;
    if (x < 0 || x > 15 || y < 0 || y >= ROOM_H) return 100;
    return far[place.room][y][x];
}

long long progress(void)
{
    static const struct { int flag, room; char c; } goals[] = {
        { MET, 0, 'f' }, { HERBS, 0, 'g' }, { SWORD, 1, 'c' }, { RING, 3, 'C' }, { COIN, 2, 'b' }, { KNIGHT, 4, 'n' }, { OPEN, 2, 'D' }, { KING, 5, 'k' },
    };
    long long v = 0;
    int i, weak = party[0].level < 5 && (flags & RING);
    for (i = 0; i < 8; i++) {
        if (flags & goals[i].flag) {
            v += 100000;
            continue;
        }
        v -= steps_to(goals[i].room, goals[i].c) * 700;
        break;
    }
    if (weak && !(flags & KNIGHT)) v += party[0].level * 9000 + party[0].xp * 40; /* learn first */
    v += party[0].hp * 60 + party[1].hp * 60 + party[0].level * 2000 + party[0].xp * 8 + bag[HERB] * 200;
    v += (mode == FIGHT) * ((foe.hp_max - foe.hp) * 60 - 3000) + saved * 3000;
    if (mode == TALK) v += talk.line * 40 + talk.chars;
    if (mode == LOST || mode == TITLE) v -= 2000000;
    if (mode == WON) v += 500000;
    return v;
}
