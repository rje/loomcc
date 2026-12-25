/* Arithmetic on IEEE single precision numbers, which `float`, `double` and
 * `long double` all are. The compiler calls these; a program that has no
 * floating point has none of them.
 *
 * Results are rounded to the nearest number, ties to the even one. Numbers
 * below 2^-126 in size are taken as and rounded to zero. */
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned long u32;
typedef short s16;
typedef long s32;

#define NOT_A_NUMBER 0x7fc00000UL
#define INFINITE 0x7f80
#define EXPONENT(high) ((s16)(((high) >> 7) & 0xff))
/* The mantissa at the top of 32 bits, with the 1 that is not written. */
#define MANTISSA(x) (((x) << 8) | 0x80000000UL)

/* A number of this sign and exponent: `m` has its highest bit set, and in the
 * lowest one whether anything was lost below it. */
static u32 made(u16 sign, s16 exponent, u32 m)
{
    u8 rest = (u8)m;

    m >>= 8;
    if (rest & 0x80) {
        /* (The mantissa's carry goes up into the exponent.) */
        if ((rest & 0x7f) || ((u8)m & 1))
            ++m;
    }
    if (exponent <= 0) {
        if (exponent < 0 || !(m & 0x1000000UL))
            return (u32)sign << 16;
        return (u32)(sign | 0x80) << 16;
    }
    if (m & 0x1000000UL)
        ++exponent;
    if (exponent >= 255)
        return (u32)(sign | INFINITE) << 16;
    return ((u32)(u16)(sign | (exponent << 7)) << 16) | (m & 0x7fffffUL);
}

/* As `made`, for an `m` whose highest bit may be anywhere, but not 0. */
static u32 made_of(u16 sign, s16 exponent, u32 m)
{
    if (!(u16)(m >> 16)) {
        m <<= 16;
        exponent -= 16;
    }
    if (!(u8)(m >> 24)) {
        m <<= 8;
        exponent -= 8;
    }
    while (!(m & 0x80000000UL)) {
        m <<= 1;
        --exponent;
    }
    return made(sign, exponent, m);
}

/* What an infinity or no number at all makes of an addition. */
static u32 beyond(u32 a, u32 b)
{
    u32 x = a & 0x7fffffffUL, y = b & 0x7fffffffUL;

    if (x > 0x7f800000UL || y > 0x7f800000UL)
        return NOT_A_NUMBER;
    if (x == 0x7f800000UL)
        return y == 0x7f800000UL && a != b ? NOT_A_NUMBER : a;
    return b;
}

u32 lcc_fadd(u32 a, u32 b)
{
    u32 m, n;
    u16 ha = (u16)(a >> 16), hb = (u16)(b >> 16), sign;
    s16 e, apart;

    if ((ha & 0x7fff) < (hb & 0x7fff) || ((ha & 0x7fff) == (hb & 0x7fff) && (u16)a < (u16)b)) {
        m = a;
        a = b;
        b = m;
        ha = (u16)(a >> 16);
        hb = (u16)(b >> 16);
    }
    /* Now a is the larger one. */
    e = EXPONENT(ha);
    apart = EXPONENT(hb);
    if (e == 255)
        return beyond(a, b);
    if (!apart) {
        if (!e)
            return (u32)(u16)(ha & hb & 0x8000) << 16;
        return a;
    }
    apart = e - apart;
    if (apart > 25)
        return a;
    sign = ha & 0x8000;
    m = MANTISSA(a) >> 1;
    n = MANTISSA(b) >> 1;
    if (apart >= 16) {
        n = (n >> 16) | ((u16)n != 0);
        apart -= 16;
    }
    if (apart >= 8) {
        n = (n >> 8) | ((u8)n != 0);
        apart -= 8;
    }
    while (apart) {
        n = (n >> 1) | ((u8)n & 1);
        --apart;
    }
    if ((ha ^ hb) & 0x8000) {
        m -= n;
        if (!m)
            return 0;
        return made_of(sign, e + 1, m);
    }
    m += n;
    if (m & 0x80000000UL)
        return made(sign, e + 1, m);
    return made(sign, e, m << 1);
}

u32 lcc_fsub(u32 a, u32 b)
{
    return lcc_fadd(a, b ^ 0x80000000UL);
}

u32 lcc_fmul(u32 a, u32 b)
{
    u32 low, high;
    u16 ha = (u16)(a >> 16), hb = (u16)(b >> 16), sign = (ha ^ hb) & 0x8000;
    s16 ea = EXPONENT(ha), eb = EXPONENT(hb);
    u8 ta, tb;

    if (ea == 255 || eb == 255) {
        a &= 0x7fffffffUL;
        b &= 0x7fffffffUL;
        if (a > 0x7f800000UL || b > 0x7f800000UL || !ea || !eb)
            return NOT_A_NUMBER;
        return (u32)(sign | INFINITE) << 16;
    }
    if (!ea || !eb)
        return (u32)sign << 16;
    ta = (u8)ha | 0x80;
    tb = (u8)hb | 0x80;
    low = (u32)(u16)a * (u16)b;
    high = (low >> 16) + (u32)(u16)a * tb + (u32)(u16)b * ta + ((u32)(u16)((u16)ta * tb) << 16);
    ea += eb - 126;
    if (!(high & 0x80000000UL)) {
        high = (high << 1) | ((u16)low >> 15);
        low <<= 1;
        --ea;
    }
    return made(sign, ea, high | ((u16)low != 0));
}

u32 lcc_fdiv(u32 a, u32 b)
{
    u32 q, m, n;
    u16 ha = (u16)(a >> 16), hb = (u16)(b >> 16), sign = (ha ^ hb) & 0x8000;
    s16 ea = EXPONENT(ha), eb = EXPONENT(hb);
    u8 k;

    if (ea == 255) {
        if ((a & 0x7fffffffUL) > 0x7f800000UL || eb == 255)
            return NOT_A_NUMBER;
        return (u32)(sign | INFINITE) << 16;
    }
    if (eb == 255)
        return (b & 0x7fffffffUL) > 0x7f800000UL ? NOT_A_NUMBER : (u32)sign << 16;
    if (!eb)
        return ea ? (u32)(sign | INFINITE) << 16 : NOT_A_NUMBER;
    if (!ea)
        return (u32)sign << 16;
    m = (a & 0x7fffffUL) | 0x800000UL;
    n = (b & 0x7fffffUL) | 0x800000UL;
    ea += 126 - eb;
    if (m >= n)
        ++ea;
    else
        m <<= 1;
    /* 1 bit before the point, 23 behind it, and one to round by. */
    q = 0;
    for (k = 25; k; --k) {
        q <<= 1;
        if (m >= n) {
            m -= n;
            q |= 1;
        }
        m <<= 1;
    }
    return made(sign, ea, (q << 7) | (m != 0));
}

/* -1, 0 or 1; or 2 where one is not a number. */
s16 lcc_fcmp(u32 a, u32 b)
{
    u16 ha = (u16)(a >> 16), hb = (u16)(b >> 16), xa = ha & 0x7fff, xb = hb & 0x7fff;
    s16 more;

    if (xa > INFINITE || xb > INFINITE || (xa == INFINITE && (u16)a) || (xb == INFINITE && (u16)b))
        return 2;
    if (xa < 0x80) {
        if (xb < 0x80)
            return 0;
        return hb & 0x8000 ? 1 : -1;
    }
    more = ha & 0x8000 ? -1 : 1;
    if (xb < 0x80 || ((ha ^ hb) & 0x8000))
        return more;
    if (xa == xb) {
        if ((u16)a == (u16)b)
            return 0;
        return (u16)a > (u16)b ? more : -more;
    }
    return xa > xb ? more : -more;
}

u32 lcc_utof(u32 n)
{
    if (!n)
        return 0;
    return made_of(0, 158, n);
}

u32 lcc_itof(s32 n)
{
    if (!n)
        return 0;
    if (n < 0)
        return made_of(0x8000, 158, (u32)-n);
    return made_of(0, 158, (u32)n);
}

/* Towards 0. Numbers that do not fit give the last one that does. */
static u32 whole(u32 a, s16 e)
{
    u32 m = MANTISSA(a);

    e = 158 - e;
    if (e >= 16) {
        m >>= 16;
        e -= 16;
    }
    if (e >= 8) {
        m >>= 8;
        e -= 8;
    }
    while (e) {
        m >>= 1;
        --e;
    }
    return m;
}

s32 lcc_ftoi(u32 a)
{
    u16 h = (u16)(a >> 16);
    s16 e = EXPONENT(h);
    s32 n;

    if (e < 127)
        return 0;
    if (e >= 158)
        return h & 0x8000 ? -0x7fffffffL - 1 : 0x7fffffffL;
    n = (s32)whole(a, e);
    return h & 0x8000 ? -n : n;
}

u32 lcc_ftou(u32 a)
{
    u16 h = (u16)(a >> 16);
    s16 e = EXPONENT(h);

    if (e < 127)
        return 0;
    if (h & 0x8000)
        return (u32)lcc_ftoi(a);
    if (e > 158)
        return 0xffffffffUL;
    return whole(a, e);
}
