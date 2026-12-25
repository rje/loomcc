/* Counters that are left out for the variables that step along with them. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

struct body {
    i16 x, y;
    u8 kind, hits;
    u8 more[54];
};
static struct body bodies[5];
static u16 seen;

static void place(void)
{
    u8 k;

    for (k = 0; k < 5; ++k) {
        bodies[k].x = k * 10;
        bodies[k].y = k & 1;
        bodies[k].kind = k != 3;
        bodies[k].hits = 0;
    }
}

static void collide(i16 near)
{
    i16 i, j;

    for (i = 0; i < 5; ++i) {
        if (!bodies[i].kind)
            continue;
        for (j = 0; j < 5; ++j) {
            if (j != i && bodies[j].kind) {
                i16 d = bodies[i].x - bodies[j].x;

                if (d < near && d > -near)
                    ++bodies[j].hits;
            }
        }
    }
}

static u16 pairs(void)
{
    u8 i, j;
    u16 n = 0;

    for (i = 0; i < 5; ++i)
        for (j = 0; j < 5; ++j) {
            if (i == j)
                n += 0x100;
            else if (bodies[i].y == bodies[j].y)
                ++n;
        }
    return n;
}

static u16 but_one(void)
{
    u8 i;
    u16 n = 0;

    for (i = 0; i < 5; ++i) {
        if (i == 2)
            continue;
        n += bodies[i].x;
    }
    return n;
}

static u16 both(void)
{
    i16 i, j = 2;
    u16 n = 0;

    /* (i is read between its step and that of the other.) */
    for (i = 0; i != 5;) {
        n += bodies[i].x;
        ++i;
        if (i == j)
            n += 1000;
        seen = i;
    }
    return n;
}

int main(void)
{
    place();
    collide(15);
    CHECK(bodies[0].hits == 1 && bodies[1].hits == 2 && bodies[2].hits == 1 && bodies[3].hits == 0 && bodies[4].hits == 0);
    place();
    collide(100);
    CHECK(bodies[0].hits == 3 && bodies[1].hits == 3 && bodies[2].hits == 3 && bodies[3].hits == 0 && bodies[4].hits == 3);
    CHECK(pairs() == 0x500 + 8);
    CHECK(but_one() == 80);
    CHECK(both() == 1100 && seen == 5);
    return 0;
}
