/* For record.py: how the war goes for the player. */
#include "siege.h"

long long standing(void)
{
    long long v = 0;
    int i, near = 999;
    for (i = 0; i < UNITS; i++)
        if (units[i].hp > 0) v += (units[i].team ? -1 : 1) * (units[i].hp * 100L + 1500);
    for (i = 0; i < 6; i++)
        if (units[i].hp > 0) {
            int j;
            for (j = 6; j < UNITS; j++)
                if (units[j].hp > 0) near = MIN(near, (int)cells_apart(units[i].cell, units[j].cell));
            v += units[i].done * 60;
        }
    v += game.turn * 400 - near * 40;
    if (game.phase == OVER) v += game.winner ? -100000 : 100000;
    if (game.phase == TITLE) v -= 200000;
    return v;
}
