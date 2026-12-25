/* Local arrays of constants, which may be tables in ROM, and those that may
   not. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static u8 literal(u8 row, u8 col)
{
    return (u8[]){0, 2, 4, 6, 32, 34, 36, 38, 64, 66, 68, 70}[row * 4 + col];
}

static u16 some(u8 i)
{
    const u16 t[6] = {100, 200, 0xffff};

    return t[i];
}

static u8 walked(void)
{
    u8 t[] = {3, 1, 4, 1, 5, 0};
    u8 *p = t, n = 0;

    while (*p)
        n = n * 2 + *p++;
    return n + (u8)(p - t);
}

static const u8 *names(u8 i)
{
    static const u8 one[] = "one", two[] = "two";
    const u8 *t[] = {one, two, one + 1};

    return t[i];
}

static u8 written(u8 i)
{
    u8 t[4] = {9, 8, 7, 6};

    t[i & 3]++;
    return t[0] * 16 + t[3];
}

static void fill(u8 *t)
{
    t[1] = 77;
}

static u8 given(u8 i)
{
    u8 t[4] = {1, 2, 3, 4};

    fill(t);
    return t[i];
}

static u16 again(u8 n)
{
    u16 sum = 0;
    u8 i, k;

    for (i = 0; i < n; ++i) {
        u8 t[] = {1, 2, 3, 4};

        for (k = 0; k < 4; ++k) {
            sum += t[k];
            if (i == 1)
                t[k] = 50;
        }
    }
    return sum;
}

static u16 later(u8 i, u8 which)
{
    u16 t[4];

    if (which) {
        t[0] = 10;
        t[1] = 20;
        t[2] = 30;
        t[3] = 40;
    } else {
        t[0] = 1;
        t[1] = 2;
        t[2] = 3;
        t[3] = 4;
    }
    return t[i];
}

static u8 apart(u8 i)
{
    u8 a[] = {5, 6, 7}, b[] = {5, 6, 7};
    u8 *p = i ? a : b;

    return (p == a) * 2 + (p == b) + a[i] + b[i];
}

static u16 partly(u16 x, u8 i)
{
    u16 t[5] = {x, 2, x};

    return t[i] + t[4 - i];
}

struct point {
    i8 x, y;
};

static i16 points(u8 i)
{
    struct point p[4] = {{1, -2}, {-3, 4}, {5, -6}, {-7, 8}};

    return p[i].x * 10 + p[3 - i].y;
}

int main(void)
{
    volatile u8 zero = 0, one = 1, two = 2, three = 3;

    CHECK(literal(one, two) == 36 && literal(two, three) == 70 && literal(zero, zero) == 0);
    CHECK(some(zero) == 100 && some(two) == 0xffff && some(three) == 0 && some(three + two) == 0);
    CHECK(walked() == 3 * 16 + 8 + 4 * 4 + 2 + 5 + 5);
    CHECK(names(zero)[0] == 'o' && names(one)[2] == 'o' && names(two)[0] == 'n');
    CHECK(written(zero) == 0xa6 && written(three) == 0x97 && written(one) == 0x96);
    CHECK(given(one) == 77 && given(two) == 3);
    CHECK(again(one) == 10 && again(three) == 30);
    CHECK(later(two, one) == 30 && later(two, zero) == 3);
    CHECK(apart(one) == 14 && apart(zero) == 11);
    CHECK(partly(7, zero) == 7 && partly(7, one) == 2 && partly(7, two) == 14);
    CHECK(points(zero) == 18 && points(one) == -36 && points(three) == -72);
    return 0;
}
