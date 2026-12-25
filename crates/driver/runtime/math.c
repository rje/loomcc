/* The functions of <math.h>, in IEEE single precision (as `double` is too).
 * A program has those of them that it calls. */
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned long u32;
typedef short s16;
typedef long s32;

typedef union {
    float f;
    u32 bits;
    struct {
        u16 low, high;
    } w;
} Number;

#define EXPONENT(n) ((s16)(((n).w.high >> 7) & 0xff))

/* The bits below the point of a number of exponent 127 + e. */
static u32 fraction_bits(s16 e)
{
    u32 m = 0x7fffffUL;

    if (e >= 16) {
        m >>= 16;
        e -= 16;
    }
    if (e >= 8) {
        m >>= 8;
        e -= 8;
    }
    while (e > 0) {
        m >>= 1;
        --e;
    }
    return m;
}

double fabs(double x)
{
    Number n;

    n.f = x;
    n.w.high &= 0x7fff;
    return n.f;
}

double trunc(double x)
{
    Number n;
    s16 e;

    n.f = x;
    e = EXPONENT(n) - 127;
    if (e < 0) {
        n.w.low = 0;
        n.w.high &= 0x8000;
    } else if (e < 23) {
        n.bits &= ~fraction_bits(e);
    }
    return n.f;
}

double floor(double x)
{
    double t = trunc(x);

    return t > x ? t - 1.0 : t;
}

double ceil(double x)
{
    double t = trunc(x);

    return t < x ? t + 1.0 : t;
}

/* To the nearest whole number, halves away from 0. */
double round(double x)
{
    double t = trunc(x);

    if (fabs(x - t) >= 0.5)
        return x < 0.0 ? t - 1.0 : t + 1.0;
    return t;
}

double modf(double x, double *whole)
{
    *whole = trunc(x);
    return x - *whole;
}

double fmin(double a, double b)
{
    return a < b || b != b ? a : b;
}

double fmax(double a, double b)
{
    return a > b || b != b ? a : b;
}

/* x = m * 2^*exponent, 0.5 <= |m| < 1. */
double frexp(double x, int *exponent)
{
    Number n;
    s16 e;

    n.f = x;
    e = EXPONENT(n);
    *exponent = 0;
    if (!e || e == 255)
        return x;
    *exponent = e - 126;
    n.w.high = (n.w.high & 0x807f) | (126 << 7);
    return n.f;
}

double ldexp(double x, int by)
{
    Number n;
    s16 e;

    n.f = x;
    e = EXPONENT(n);
    if (!e || e == 255)
        return x;
    if (by > 300)
        by = 300;
    if (by < -300)
        by = -300;
    e += by;
    if (e <= 0) {
        n.w.low = 0;
        n.w.high &= 0x8000;
    } else if (e >= 255) {
        n.w.low = 0;
        n.w.high = (n.w.high & 0x8000) | 0x7f80;
    } else {
        n.w.high = (n.w.high & 0x807f) | (u16)(e << 7);
    }
    return n.f;
}

/* What is left of x when y is taken from it as often as it goes. */
double fmod(double x, double y)
{
    double left = fabs(x), part;
    Number a, b;

    y = fabs(y);
    if (!(y > 0.0) || !(left - left == 0.0))
        return (x - x) / (y - y);
    b.f = y;
    while (left >= y) {
        a.f = left;
        part = ldexp(y, EXPONENT(a) - EXPONENT(b));
        if (part > left)
            part = ldexp(part, -1);
        left -= part;
    }
    return x < 0.0 ? -left : left;
}

double sqrt(double x)
{
    Number n;
    u32 left, root, bit;
    s16 e;

    n.f = x;
    e = EXPONENT(n);
    if (!e || n.bits == 0x7f800000UL)
        return x;
    if (n.w.high & 0x8000)
        return (x - x) / (x - x);
    left = (n.bits & 0x7fffffUL) | 0x800000UL;
    e -= 127;
    if (e & 1)
        left <<= 1;
    /* A bit of the root at a time, and one more to round by. */
    left <<= 1;
    root = 0;
    for (bit = 0x1000000UL; bit; bit >>= 1) {
        if (left >= root + bit) {
            left -= root + bit;
            root += bit + bit;
        }
        left <<= 1;
    }
    root = (root + 2) >> 2;
    n.bits = (root & 0x7fffffUL) + ((u32)(u16)((e >> 1) + 127) << 23);
    return n.f;
}

/* The sine of x and `quarters` right angles more. */
static double wave(double x, u16 quarters)
{
    double z, r;
    s32 n;

    if (!(fabs(x) < 1000000.0))
        return x - x;
    n = (s32)(x * 0.636619772 + (x < 0.0 ? -0.5 : 0.5));
    if (n) {
        z = (double)n;
        x = ((x - z * 1.5703125) - z * 4.837512969970703e-4) - z * 7.549789954891882e-8;
    }
    quarters += (u16)n;
    z = x * x;
    if (quarters & 1)
        r = 1.0 - 0.5 * z + z * z * (4.16664457e-2 + z * (-1.38873063e-3 + z * 2.44312392e-5));
    else
        r = x + x * z * (-0.16666654 + z * (8.33213e-3 - z * 1.9511e-4));
    return quarters & 2 ? -r : r;
}

double sin(double x)
{
    return wave(x, 0);
}

double cos(double x)
{
    return wave(x, 1);
}

double tan(double x)
{
    return wave(x, 0) / wave(x, 1);
}

double atan(double x)
{
    double y = fabs(x), z, base = 0.0;

    if (y > 2.41421356) {
        base = 1.57079633;
        y = -1.0 / y;
    } else if (y > 0.414213562) {
        base = 0.785398163;
        y = (y - 1.0) / (y + 1.0);
    }
    z = y * y;
    y = base + (y + y * z * (-0.33332927 + z * (0.19976725 + z * (-0.13865809 + z * 8.011864e-2))));
    return x < 0.0 ? -y : y;
}

double atan2(double y, double x)
{
    double a;

    if (x == 0.0) {
        if (y == 0.0)
            return 0.0;
        return y < 0.0 ? -1.57079633 : 1.57079633;
    }
    a = atan(y / x);
    if (x < 0.0)
        a += y < 0.0 ? -3.14159265 : 3.14159265;
    return a;
}

double asin(double x)
{
    return atan2(x, sqrt((1.0 - x) * (1.0 + x)));
}

double acos(double x)
{
    return atan2(sqrt((1.0 - x) * (1.0 + x)), x);
}

double exp(double x)
{
    double z;
    s16 n;

    if (x > 89.0)
        return ldexp(1.0, 300);
    if (x < -88.0)
        return 0.0;
    n = (s16)(x * 1.44269504 + (x < 0.0 ? -0.5 : 0.5));
    z = (double)n;
    x = (x - z * 0.693145751953125) - z * 1.42860682e-6;
    z = 1.0 + (x + x * x * (0.5 + x * (0.16666507 + x * (4.166617e-2 + x * (8.37032e-3 + x * 1.3953e-3)))));
    return ldexp(z, n);
}

double log(double x)
{
    double s, z, f;
    int e;

    if (!(x > 0.0))
        return x == 0.0 ? -ldexp(1.0, 300) : (x - x) / (x - x);
    if (x - x != 0.0)
        return x;
    x = frexp(x, &e);
    if (x < 0.707106781) {
        x += x;
        --e;
    }
    f = x - 1.0;
    s = f / (x + 1.0);
    z = s * s;
    s = s + s + s * z * (0.66666783 + z * (0.39976612 + z * 0.29898659));
    f = (double)e;
    return f * 0.693145751953125 + (s + f * 1.42860682e-6);
}

double log10(double x)
{
    return log(x) * 0.434294482;
}

double log2(double x)
{
    return log(x) * 1.44269504;
}

double pow(double x, double y)
{
    double r, whole = trunc(y);
    u16 n;

    if (whole == y && fabs(y) <= 64.0) {
        n = (u16)fabs(y);
        r = 1.0;
        for (;;) {
            if (n & 1)
                r *= x;
            n >>= 1;
            if (!n)
                break;
            x *= x;
        }
        return y < 0.0 ? 1.0 / r : r;
    }
    if (x == 0.0)
        return y > 0.0 ? 0.0 : ldexp(1.0, 300);
    r = exp(y * log(fabs(x)));
    if (x < 0.0) {
        if (whole != y)
            return (x - x) / (x - x);
        if (fmod(whole, 2.0) != 0.0)
            return -r;
    }
    return r;
}

double hypot(double x, double y)
{
    return sqrt(x * x + y * y);
}
