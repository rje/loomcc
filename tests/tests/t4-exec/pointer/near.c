// Pointers that only ever point at variables, only ever at constants, at
// both, at nothing: with their bank or without.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: host16 pointers in structs have 16 bits there, those of the host 64
#include "loomcc-test.h"

#if defined(__loomcc__)
void *memset(void *, int, unsigned);
void *memcpy(void *, const void *, unsigned);
#else
#define memset set_
#define memcpy copy_
static void set_(void *d, u8 v, u16 n) { u8 *p = d; while (n--) *p++ = v; }
static void copy_(void *d, const void *s, u16 n) { u8 *p = d; const u8 *q = s; while (n--) *p++ = *q++; }
#endif

struct node { u16 key; struct node *next; u8 tag, pad[3]; u16 sum; };
struct big { u8 b[40]; };
struct small { u16 a, b, c; };

struct node nodes[6], spare;
const struct node fixed = {900, 0, 7, {1, 2, 3}, 90};
struct big bigs[3];
const struct big rom_big = {{1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20}};
struct small smalls[4];
const u16 table[8] = {10, 20, 30, 40, 50, 60, 70, 80};
u16 ram[16];
u8 raw[64];
volatile u8 one = 1, five = 5, zero = 0;

/* In variables: one near, one either, one of constants, one never set. */
static struct node *cur, *unset;
static const struct node *any;
static const u16 *from;
static u16 *slots[3];
struct node *shown;

/* Enough in each to stay a function. */
#define WORK(e) do { u8 q; for (q = 0; q < five; q++) (e)->sum += q * (e)->tag; } while (0)

static u16 ram_only(struct node *n) { WORK(n); n->tag += 3; return n->sum + n->key; }
static u16 mixed(const struct node *n) { u8 q; u16 s = 0; for (q = 0; q < five; q++) s += n->key + n->pad[q & 1]; return s; }
static u16 maybe(struct node *n) { if (!n) return 5; WORK(n); return n->sum; }

static struct node *pick(u8 k) { u8 q; for (q = 0; q < 6; q++) if (nodes[q].tag == k) return &nodes[q]; return 0; }
static const struct node *pick_any(u8 k) { u8 q; for (q = 0; q < 6; q++) if (nodes[q].tag == k) return &nodes[q]; return &fixed; }

/* A variable or null, and nobody asks for more. */
static struct node *held;
static struct node *hold(u8 k) { u8 q; for (q = 0; q < 6; q++) if (nodes[q].pad[1] == k) return &nodes[q]; return 0; }
static u16 weigh(struct node *n) { if (!n) return 3; WORK(n); return n->sum; }
static u16 holds(void)
{
    u16 s = weigh(held);
    held = hold(4); s = s * 4 + weigh(held);
    held = hold(5); s = s * 4 + weigh(held) + (held != 0);
    held = hold(6); s = s * 4 + (held == &nodes[3]) + weigh(held + one);
    if (held && held->key == 300) held = 0;
    return s * 4 + (held ? 1 : 2) + weigh(hold(five * 2));
}

/* Through a table. */
static void up(struct node *n) { WORK(n); n->key++; }
static void down(struct node *n) { WORK(n); n->key -= 2; }
static void (*const acts[2])(struct node *) = {up, down};
/* Through a variable, and with a constant. */
static u16 look(const struct node *n) { return mixed(n) + 1; }
static u16 look2(const struct node *n) { return mixed(n) * 2; }
static u16 (*looks)(const struct node *);

/* Calls itself. */
static u16 depth(struct node *n, u8 left)
{
    u16 here[3];
    here[0] = n->key; here[1] = left; here[2] = 3;
    if (left) { ram_only(n); return depth(n + 1, left - 1) + here[0] + here[1] * here[2]; }
    return here[0];
}

static u16 fill(u16 *p, u8 n, u16 v) { u16 s = 0; while (n--) { *p++ = v; s += v; v += 3; } return s; }
static u16 total(const u16 *p, u8 n) { u16 s = 0; while (n--) s += *p++; return s; }
static u16 back(u16 *end, u8 n) { u16 s = 0; do { s = s * 2 + end[-1]; end[-2] ^= 1; end--; } while (--n); return s; }

static void setup(void)
{
    u8 i;
    for (i = 0; i < 6; i++) {
        nodes[i].key = 100 * i; nodes[i].tag = i + 1; nodes[i].sum = i;
        nodes[i].pad[0] = i; nodes[i].pad[1] = 2 * i;
        nodes[i].next = i < 5 ? &nodes[i + 1] : 0;
    }
}

static u16 list(void)
{
    struct node *n; u16 s = 0;
    for (n = nodes; n; n = n->next) s = s * 3 + n->key;
    for (cur = &nodes[one]; cur != &nodes[5]; cur++) s += cur->key ^ cur->tag;
    return s + (u16)(cur - nodes);
}

static u16 variables(void)
{
    u16 s = 0;
    if (!unset) s = 1;
    cur = &nodes[2]; s += ram_only(cur);
    cur = one ? &spare : cur; cur->key = 77; s += spare.key;
    any = &fixed; s += any->key;
    if (one) any = cur;
    s += any->key;
    from = table; s += from[five];
    from += 2; s += *from;
    slots[zero] = &ram[3]; slots[1] = ram; *slots[0] = 500; s += ram[3];
    shown = &nodes[3]; s += shown->key;
    cur = 0; s += maybe(cur) + (cur == 0);
    return s;
}

static u16 compares(void)
{
    struct node *a = pick(3), *b = pick(99), *c = &nodes[2];
    const struct node *d = pick_any(3), *e = pick_any(99);
    u16 s = 0;
    if (a == c) s |= 1;
    if (!b) s |= 2;
    if (a != b) s |= 4;
    if (d == a) s |= 8;
    if (e == &fixed) s |= 16;
    if (d != e) s |= 32;
    if (a < c + 1) s |= 64;
    if (c >= a && a > nodes) s |= 128;
    if (b == pick(98)) s |= 256;
    if ((i32)a == (i32)c) s |= 512;
    if (b == e) s |= 1024;
    if (a - 2 == nodes) s |= 2048;
    return s;
}

static u16 blocks(void)
{
    struct big here, *p = &bigs[one], *q = &here; struct small *t = &smalls[2]; u16 s = 0; u8 i;
    *p = rom_big; *q = *p; q->b[39] = 66; bigs[2] = *q; bigs[0] = bigs[1];
    for (i = 0; i < 40; i += 3) s = s * 2 + bigs[2].b[i] + p[-1].b[i];
    t->a = 11; t->b = 22; t->c = 33; t[1] = t[0]; t[-1] = t[1]; t[zero] = t[-1];
    s += smalls[1].b + smalls[3].c + smalls[2].a;
    memset(raw + 3, 7, 20); memset(&raw[five * 6], 9, 5); memcpy(raw + one, table, 6);
    for (i = 0; i < 40; i++) s += raw[i] ^ i;
    return s;
}

/* A word and a half, and half a word. */
static i32 wide(i32 *p, u8 *b) { u8 i; for (i = 0; i < five; i++) { p[1] += p[0] + i; *(b + i) += (u8)p[1]; b[i + 1]--; } return p[1]; }

static u16 longs(void)
{
    i32 v[3]; u16 s; u8 i;
    v[0] = 40000; v[1] = 1000; v[2] = -1;
    for (i = 0; i < 10; i++) raw[i] = i * 5;
    s = (u16)(wide(v, raw) >> 4) + (u16)v[2];
    for (i = 0; i < 10; i++) s = s * 3 + raw[i];
    return s;
}

/* A pointer to a pointer; the address of a parameter. */
static void swap(struct node **a, struct node **b) { struct node *t = *a; *a = *b; *b = t; WORK(*a); }
static u16 twice(struct node *n) { struct node *m = &nodes[4], **pp = &n; swap(&n, &m); (*pp)->key++; return n->key * 2 + m->key; }

int main(void)
{
    u8 i; u16 s;
    setup();
    CHECK(list() == 18911);
    CHECK(variables() == 2183);
    setup();
    CHECK(compares() == 3071);
    CHECK(holds() == 3151);
    CHECK(mixed(&nodes[3]) == 1521);
    CHECK(mixed(&fixed) == 4507);
    CHECK(maybe(0) + maybe(&nodes[1]) + maybe(pick(4)) == 69);
    for (i = 0; i < 6; i++) acts[i & 1](&nodes[i]);
    s = 0;
    for (i = 0; i < 6; i++) s = s * 5 + nodes[i].key + nodes[i].sum;
    CHECK(s == 35726u);
    looks = one ? look2 : look; s = looks(&fixed); looks = look; s += looks(nodes + 2);
    CHECK(s == 10034);
    CHECK(depth(nodes, 4) == 1029);
    CHECK(fill(ram + 1, 9, 50) == 558);
    CHECK(total(ram, 12) + total(table + 1, 7) == 908);
    CHECK(back(ram + 9, 6) == 4313);
    CHECK(blocks() == 60109u);
    CHECK(longs() == 39776u);
    CHECK(twice(&nodes[1]) == 902);
    return 0;
}
