#include "dustlap.h"

/* 24.8 by 24.8, from parts, as 32 bits are not enough for the product. */
fixed fmul(fixed a, fixed b)
{
    u8 minus = 0;
    u32 x, y, high, mid, low;
    if (a < 0) { a = -a; minus = 1; }
    if (b < 0) { b = -b; minus ^= 1; }
    x = (u32)a;
    y = (u32)b;
    high = (x >> 16) * (y & 0xffff) + (y >> 16) * (x & 0xffff);
    mid = (x & 0xffff) * (y >> 8 & 0xff);
    low = (x & 0xffff) * (y & 0xff);
    low = (high << 8) + mid + (low >> 8);
    return minus ? -(fixed)low : (fixed)low;
}

struct vec vec_sub(struct vec a, struct vec b)
{
    a.x -= b.x;
    a.y -= b.y;
    return a;
}

fixed distance(struct vec a, struct vec b)
{
    struct vec d = vec_sub(a, b);
    s16 x = (s16)(d.x >> 8), y = (s16)(d.y >> 8);
    return FIX(root((u32)((s32)x * x) + (u32)((s32)y * y)));
}

u8 heading_to(struct vec from, struct vec to)
{
    struct vec d = vec_sub(to, from);
    return direction((s16)(d.x >> 10), (s16)(d.y >> 10));
}
