// Loop counters, objects in arrays and work moved to where it is wanted.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom [tcc-long16] 816-tcc's long is 16 bits
#include "loomcc-test.h"

typedef signed char s8;
struct foe { int x, y; u8 kind, hp; int seen; u8 pad[11]; };
struct foe foes[12], more[5];
u8 bytes[300];
u16 words[40], seen;
volatile u8 two = 2, three = 3, zero = 0;

static void mark(struct foe *e) { e->seen += e->kind; seen += (u16)(e - foes); }
static void none(struct foe *e) { e->seen--; }
void (*const act[])(struct foe *) = {none, mark, none, mark};

/* One variable for all loops. */
static u16 reused(void)
{
    u8 i; u16 s = 0;
    for (i = 0; i < 12; i++) { foes[i].x = i * 3; foes[i].kind = i & 3; }
    for (i = 0; i < 40; i++) words[i] = i + 5;
    for (i = 39; i != 255; i--) s += words[i] ^ i;
    for (i = 3; i < 250; i += 7) s = s * 3 + i;
    for (i = 0; i < 5; ++i) { more[i].y = 100 - i; more[i].hp = 9; }
    i = 7;
    s += i;
    return s;
}

/* The counter only counts: but how often? */
static u16 counts(void)
{
    u16 n = 0, k; u8 i; s8 j; int d;
    for (i = 0; i != 10; i += 2) n++;
    for (i = 250; i >= 10; i += 3) n += 16;
    i = 0;
    do n += 256; while (++i);
    for (j = -5; j < 5; j++) n++;
    for (j = 5; j > -5; j -= 3) n += 3;
    for (d = -3; d <= 3; d++) n ^= 0x55;
    for (d = 32760; d > 0; d -= 8000) n += 7;
    for (k = 65530u; k; k++) n += 11;
    for (k = 0; k < 1000; k += 999) n += 13;
    for (d = 1; d < 0; d++) n = 0;
    return n;
}

/* Read after the loop, or on the way out of it. */
static u16 after(u8 want)
{
    u8 i, k; u16 r;
    for (i = 0; i < 12; i++)
        if (foes[i].kind == want) break;
    r = i;
    for (i = 0; i < 12; i++) if (foes[i].x > 20) goto out;
    i = 77;
out:
    for (k = 0; k < i; k++) r += k;
    return r * 100 + i;
}

/* A limit that is a byte; conditions in a row. */
static struct foe *find(struct foe *all, u8 n, int x, int y)
{
    u8 i;
    for (i = 0; i < n; ++i) {
        struct foe *e = &all[i];
        if (x >= e->x && x < e->x + 3 && y >= e->y && (u16)(y - e->y) < 1000) return e;
    }
    return 0;
}

/* The pointer is wanted by one pass in four, after its inputs changed. */
static u16 pass(void)
{
    u8 i; u16 r = 0;
    for (i = 0; i < 12; i++) {
        struct foe *e = &foes[i];
        if (e->kind == 0) continue;
        e->hp += i;
        act[e->kind](e);
        if (e->kind == 3) { r += e->hp; e->y = i; }
    }
    return r;
}

static u16 late(int i, int n)
{
    struct foe *e = &foes[i];
    long both = (long)i * 1000L + n;
    int was = i;
    if (n > 5) {
        i += 2;
        if (n > 9) return (u16)(e - foes) * 256 + (u16)i + (u16)both;
        e->y += i;
    }
    return was + i;
}

/* Indexes below zero, from a pointer into the middle. */
static u16 below(int i)
{
    struct foe *m = &foes[i + 6], *k = foes + 6;
    u8 *b = bytes + 200;
    b[i * 40] = 9;
    m->hp = 40; k[i].hp += 2;
    return foes[i + 6].hp + bytes[200 + i * 40] + (u16)(m - foes);
}

static u16 nested(void)
{
    u8 i, j; u16 s = 0;
    for (i = 0; i < 5; i++)
        for (j = 0; j < 3; j++) {
            struct foe *e = &more[i];
            e->pad[j] = i * 3 + j;
            s += e->pad[j] * e->hp + e->y;
            if (j == i) i += zero;
        }
    for (i = 0; i < 5; i++) { s ^= more[i].pad[2]; for (j = i; j; j--) s += j; }
    return s;
}

/* A counter kept between two runs of the inner loop. */
static u16 kept(void)
{
    u8 i, j = 0; u16 n = 0;
    for (i = 0; i < 4; i++) {
        while (j < 10) { j += three; n++; words[j] = n; }
        j -= 7;
    }
    return n * 256 + j;
}

int main(void)
{
    u16 k; struct foe *e;
    CHECK(reused() == 61821u);
    CHECK(counts() == 237);
    CHECK(after(2) == 2307);
    e = find(foes, 12, 10, 0); CHECK(e == foes + 3);
    e = find(foes, 3, 10, 0); CHECK(e == 0);
    e = find(foes, zero, 0, 0); CHECK(e == 0);
    k = pass(); CHECK(k == 21); CHECK(foes[7].y == 7 && foes[6].y == 0);
    CHECK(seen == 36);
    CHECK(foes[3].seen == 3 && foes[2].seen == -1 && foes[0].seen == 0);
    CHECK(late(4, 3) == 8); CHECK(late(4, 7) == 10); CHECK(foes[4].y == 6);
    CHECK(late(two, 10) == 2526);
    CHECK(below(-5) == 52); CHECK(below(zero) == 57); CHECK(below(two) == 59);
    CHECK(nested() == 2437); CHECK(nested() == 2437);
    CHECK(kept() == 2821);
    return 0;
}
