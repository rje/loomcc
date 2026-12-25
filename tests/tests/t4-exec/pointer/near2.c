// Where a pointer comes from other than an assignment: what a variable starts
// as, half of it at a time, any element of an array, a loop to the start of a
// function. And nothing compared with nothing.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: host16 pointers in structs have 16 bits there, those of the host 64
#include "loomcc-test.h"

struct item { u16 a, b; u8 c; };
struct item items[5], spare;
const struct item fixed[2] = {{70, 71, 72}, {80, 81, 82}};
const u8 text[] = "SNES";
volatile u8 zero = 0, one = 1, two = 2;

/* They start somewhere: in ROM, in RAM. */
static const struct item *first = &fixed[1];
static struct item *other = &items[2];
static const u8 *letters = text;
static u16 started(void)
{
    u16 s = first->b * 2 + other->a + letters[2];
    if (one) { first = &items[1]; other = &spare; letters = &items[3].c; }
    return s * 2 + first->b + other->a + *letters;
}

/* A pointer written as numbers. */
union both { const struct item *p; u16 half[2]; };
static union both parts;
static u16 halves(void)
{
    union both q;
    q.p = &fixed[0];
    parts.p = &items[1];
    if (two > one) { parts.half[0] = q.half[0]; parts.half[1] = q.half[1]; }
    return parts.p->a + parts.p->c;
}

/* The other elements of an array: only [0] is ever set by its number. */
static const struct item *some[3];
static u16 elements(void)
{
    u8 i; u16 s = 0;
    some[0] = &items[1];
    for (i = 1; i < 3; i++) some[i] = &fixed[i - 1];
    some[zero] = &fixed[1];
    s = some[0]->a; some[0] = &items[4];
    for (i = 0; i < 3; i++) s = s * 2 + some[i]->b;
    return s;
}

/* Two nulls, one of which might have been in ROM. */
static struct item *mine;
static const struct item *theirs = &fixed[1];
static u16 nothing(void)
{
    u16 s = 0;
    if (mine == theirs) s |= 1;
    if (one) theirs = 0;
    if (mine == theirs) s |= 2;
    if (two) mine = &items[two];
    if (mine != theirs) s |= 4;
    if (mine == (struct item *)&fixed[one]) s |= 8;
    theirs = mine;
    if (mine == theirs) s |= 16;
    if ((const struct item *)&items[2] == theirs) s |= 32;
    return s;
}

/* Called through a table, and a loop from its first statement on. */
static u16 count(struct item *p)
{
again:
    if (p->a > 40) return p->b;
    p->b += p->a; p->a += 9; p++;
    if (p == &items[4]) p = items;
    goto again;
}
static u16 peek(struct item *p) { return p->a + p->c; }
static u16 (*const ways[2])(struct item *) = {count, peek};

int main(void)
{
    u8 i;
    for (i = 0; i < 5; i++) { items[i].a = i * 10; items[i].b = i + 1; items[i].c = 60 + i; }
    spare.a = 7;
    CHECK(started() == (81 * 2 + 20 + 'E') * 2 + 2 + 7 + 63);
    CHECK(halves() == 142);
    CHECK(elements() == ((80 * 2 + 5) * 2 + 71) * 2 + 81);
    CHECK(nothing() == 54);
    CHECK(ways[one](&items[1]) == 71);
    CHECK(ways[zero](&items[2]) == 73);
    CHECK(ways[zero](&items[3]) == 73);
    return 0;
}
