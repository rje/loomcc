/* Arguments that are pushed from where they are, in every width and by every
   way to reach them, with an order that a mistake would show. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

struct thing {
    u8 id;
    i16 x, y;
    u32 score;
    const u8 *name;
    u8 flags[3];
};
static struct thing things[4];
static u16 calls;
static u32 sum;

/* (Called through a pointer that changes, it gets its arguments on the
   stack, as assembly does.) */
static void show(u8 id, i16 x, i16 y, u8 a, u8 b, u8 c, u32 score, const u8 *name, u8 last)
{
    ++calls;
    sum = sum * 3 + id;
    sum = sum * 3 + (u16)x;
    sum = sum * 3 + (u16)y;
    sum = sum * 3 + a;
    sum = sum * 3 + b;
    sum = sum * 3 + c;
    sum = sum * 3 + score;
    sum = sum * 3 + name[1];
    sum = sum * 3 + last;
}

static void other(u8 id, i16 x, i16 y, u8 a, u8 b, u8 c, u32 score, const u8 *name, u8 last)
{
    sum += id + x + y + a + b + c + score + name[0] + last;
}

static void (*volatile way)(u8, i16, i16, u8, u8, u8, u32, const u8 *, u8) = show;

static void each(struct thing *t, u8 i)
{
    way(t->id, t->x, t->y, 1, 2, 3, t->score, t->name, t->flags[i]);
    way(things[i].id, things[i].x - 1, t->y, 0, things[i].flags[1], 255, things[i].score, things[i].name, 4);
}

static void changed(struct thing *t)
{
    i16 x = t->x;
    u8 id = t->id;

    t->x = 1000;
    t->id = 9;
    way(id, x, t->x, t->id, 7, 6, t->score + 1, t->name, id);
}

int main(void)
{
    static const u8 text[] = "names";
    u8 i, k;

    for (i = 0; i < 4; ++i) {
        things[i].id = i * 3 + 1;
        things[i].x = i * -100;
        things[i].y = i + 50;
        things[i].score = 100000ul * i + 7;
        things[i].name = text + i;
        for (k = 0; k < 3; ++k)
            things[i].flags[k] = i * 16 + k;
    }
    for (i = 0; i < 3; ++i)
        each(&things[3 - i], i);
    CHECK(calls == 6 && sum == 0xa52d15ddul);
    changed(&things[1]);
    CHECK(calls == 7 && sum == 0xe218f76eul);
    way = other;
    changed(&things[2]);
    CHECK(calls == 7 && sum == 0xe21c0867ul);
    return 0;
}
