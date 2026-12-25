/* A track is a closed line of points; the ground is painted along it. */
#include "dustlap.h"

u8 ground[MAP][MAP];
struct vec points[POINTS];

static const u8 lines[2][POINTS][2] = { /* in tiles */
    { { 64, 108 }, { 88, 108 }, { 108, 100 }, { 112, 80 }, { 98, 68 }, { 78, 66 }, { 74, 50 }, { 90, 36 }, { 82, 18 }, { 56, 16 }, { 34, 26 }, { 22, 48 }, { 20, 78 }, { 34, 102 } },
    { { 60, 112 }, { 84, 110 }, { 98, 94 }, { 88, 76 }, { 100, 58 }, { 112, 38 }, { 98, 18 }, { 74, 22 }, { 62, 42 }, { 42, 40 }, { 26, 22 }, { 14, 44 }, { 22, 70 }, { 32, 100 } },
};

/* How wide a disc is in each row from its middle. */
static const u8 round4[5] = { 4, 4, 3, 3, 1 };
static const u8 round6[7] = { 6, 6, 5, 5, 4, 3, 1 };

static void disc(s16 cx, s16 cy, u8 r, const u8 *half, u8 what, u8 over)
{
    s8 y;
    for (y = -(s8)r; y <= (s8)r; y++) {
        u8 w = half[ABS(y)], n = w * 2 + 1;
        u8 *p = &ground[cy + y][cx - w];
        for (; n; n--, p++)
            if (*p <= over) *p = what;
    }
}

static void along(u8 which, u8 r, const u8 *half, u8 what, u8 over)
{
    u8 i;
    for (i = 0; i < POINTS; i++) {
        const u8 *a = lines[which][i], *b = lines[which][(i + 1) % POINTS];
        s16 dx = b[0] - a[0], dy = b[1] - a[1];
        s16 n = MAX(ABS(dx), ABS(dy)) >> 1, k;
        for (k = 0; k < n; k++) disc(a[0] + dx * k / n, a[1] + dy * k / n, r, half, what, over);
    }
}

void track_make(u8 which)
{
    u8 x, y, i;
    for (y = 0; y < MAP; y++)
        for (x = 0; x < MAP; x++) ground[y][x] = (x * 7 + y * 13) & 4 ? GRASS2 : GRASS;
    for (y = 0; y < 12; y++) {
        u8 *p = which ? &ground[66 + y][48] : &ground[50 + y][42];
        for (x = 0; x < 16; x++) *p++ = WATER;
    }
    along(which, 6, round6, SAND, SAND);
    along(which, 4, round4, ROAD, SAND);
    /* A kerb where road and sand meet, on half of the map. */
    for (y = 1; y < 64; y++) {
        u8 *p = &ground[y][1];
        for (x = 1; x < MAP - 1; x++, p++)
            if (*p == SAND && (p[1] == ROAD || p[-1] == ROAD || p[MAP] == ROAD || p[-MAP] == ROAD)) *p = KERB;
    }
    for (i = 0; i < POINTS; i++) {
        points[i].x = FIX(lines[which][i][0] * 8);
        points[i].y = FIX(lines[which][i][1] * 8);
    }
    for (y = 0; y < 9; y++) ground[lines[which][0][1] - 4 + y][lines[which][0][0]] = LINE;
    for (i = 4; i < POINTS; i += 4)
        for (y = 0; y < 2; y++)
            for (x = 0; x < 2; x++) ground[lines[which][i][1] + y][lines[which][i][0] + x] = BOOST;
}

u8 ground_at(const struct vec *v)
{
    u16 x = (u16)(v->x >> 11) & (MAP - 1), y = (u16)(v->y >> 11) & (MAP - 1);
    return ground[y][x];
}
