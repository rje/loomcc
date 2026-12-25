/* Ways over the map: Dijkstra with a heap. */
#include "siege.h"

u8 costs[CELLS]; /* steps to each cell, FAR if there is no way */
static u8 came[CELLS];

static struct { u8 cost, cell; } heap[64];
static u8 heap_n;

static void push(u8 cost, u8 cell)
{
    u8 i;
    if (heap_n == 63) return;
    i = ++heap_n;
    while (i > 1 && heap[i >> 1].cost > cost) {
        heap[i] = heap[i >> 1];
        i >>= 1;
    }
    heap[i].cost = cost;
    heap[i].cell = cell;
}

static u8 pop(void)
{
    u8 top = heap[1].cell, i = 1, k;
    u8 cost = heap[heap_n].cost, cell = heap[heap_n].cell;
    heap_n--;
    while ((k = i << 1) <= heap_n) {
        if (k < heap_n && heap[k + 1].cost < heap[k].cost) k++;
        if (heap[k].cost >= cost) break;
        heap[i] = heap[k];
        i = k;
    }
    heap[i].cost = cost;
    heap[i].cell = cell;
    return top;
}

static u8 price(u8 kind, u8 ground)
{
    switch (ground) {
    case PATH:
    case PLAIN:
        return 1;
    case WOOD:
        if (kind == KNIGHT) return 3;
        /* fallthrough */
    case HILLS:
        return 2;
    default:
        return FAR;
    }
}

void reach(u8 who)
{
    static const s8 way[4] = { 1, -1, W, -W };
    const struct unit *u = &units[who];
    u8 i, blocked[CELLS / 8];
    for (i = 0; i < CELLS; i++) costs[i] = FAR;
    for (i = 0; i < CELLS / 8; i++) blocked[i] = 0;
    for (i = 0; i < UNITS; i++)
        if (units[i].hp > 0 && units[i].team != u->team) blocked[units[i].cell >> 3] |= 1 << (units[i].cell & 7);
    costs[u->cell] = 0;
    came[u->cell] = NOWHERE;
    heap_n = 0;
    push(0, u->cell);
    while (heap_n) {
        u8 c = pop(), d;
        for (d = 0; d < 4; d++) {
            u8 to = c + way[d], cost;
            if (to >= CELLS || (d < 2 && (to ^ c) & 0xf0)) continue;
            if (blocked[to >> 3] >> (to & 7) & 1) continue;
            cost = costs[c] + price(u->kind, terrain[to]);
            if (cost >= FAR || cost >= costs[to]) continue;
            costs[to] = cost;
            came[to] = c;
            push(cost, to);
        }
    }
}

u8 can_stop(u8 who, u8 cell)
{
    u8 there = unit_at(cell);
    return costs[cell] <= (u8)kinds[units[who].kind].steps && (there == NOWHERE || there == who);
}

/* The way there in order, without the start; how many cells. */
u8 path_to(u8 cell, u8 *path, u8 most)
{
    u8 n;
    if (came[cell] == NOWHERE) return 0;
    n = path_to(came[cell], path, most);
    if (n < most) path[n++] = cell;
    return n;
}

/* Heapsort of anything, like qsort. */
void sort(void *base, u16 n, u16 size, s16 (*order)(const void *, const void *))
{
    u8 *a = base;
    u16 start = n >> 1, end = n;
    if (n < 2) return;
    for (;;) {
        u16 at, child, k;
        if (start) start--;
        else {
            if (--end == 0) return;
            for (k = 0; k < size; k++) {
                u8 t = a[k];
                a[k] = a[end * size + k];
                a[end * size + k] = t;
            }
        }
        for (at = start; (child = at * 2 + 1) < end; at = child) {
            u8 *p, *q;
            if (child + 1 < end && order(a + child * size, a + (child + 1) * size) < 0) child++;
            p = a + at * size;
            q = a + child * size;
            if (order(p, q) >= 0) break;
            for (k = size; k--; p++, q++) {
                u8 t = *p;
                *p = *q;
                *q = t;
            }
        }
    }
}
