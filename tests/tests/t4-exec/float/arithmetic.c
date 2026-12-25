/* Floating point at run time: IEEE single precision, and `double` is the
 * same. (816-tcc has it too, in a format of its own.) */
// loomcc-do: run
// loomcc-int: 16
#include "loomcc-test.h"

typedef union {
    float f;
    u32 bits;
} number;

static u32 bits(float f)
{
    number n;

    n.f = f;
    return n.bits;
}

volatile float one = 1.0f, third = 0.333333343f, big = 16777216.0f, tiny = 1.0e-30f, minus = -2.5f, zero;
volatile double wide = 0.1;
volatile i16 seven = 7, below = -300;
volatile u16 word = 50000u;
volatile u8 byte = 200;
volatile i8 small = -7;
volatile i32 far = -100000L;
volatile u32 most = 4000000000ul;

static void arithmetic(void)
{
    CHECK(sizeof(float) == 4 && sizeof(double) == 4 && sizeof(long double) == 4);
    CHECK(bits(one) == 0x3f800000ul);
    CHECK(bits(one + third) == 0x3faaaaabul);
    CHECK(bits(one - third) == 0x3f2aaaaaul);
    CHECK(bits(third * minus) == 0xbf555556ul);
    CHECK(bits(one / minus) == 0xbecccccdul);
    CHECK(bits(one / 3.0f) == 0x3eaaaaabul);
    CHECK(big + one == big && big - one == 16777215.0f);
    CHECK(tiny * tiny == 0.0f);
    CHECK(bits(wide + 0.2) == 0x3e99999aul);
    CHECK(bits(minus / 4) == 0xbf200000ul);
    CHECK(bits(-minus) == 0x40200000ul && bits(-zero) == 0x80000000ul);
    CHECK(-zero == zero && !zero && !-zero && !!minus);
}

static void compared(void)
{
    volatile float none = zero / zero, huge = one / zero;
    u8 n = 0;

    CHECK(one > third && third < one && one >= third && third <= one && one != third && !(one == third));
    CHECK(minus < zero && minus < third && minus > -3.0f && !(minus > zero));
    CHECK(huge > big && -huge < minus && huge == huge);
    CHECK(none != none && !(none == none) && !(none < one) && !(none > one) && !(none <= one) && !(none >= one));
    if (minus)
        n |= 1;
    if (zero)
        n |= 2;
    if (!zero && third)
        n |= 4;
    n |= (one > third) << 3;
    CHECK(n == 13);
    CHECK((_Bool)third == 1 && (_Bool)zero == 0);
    CHECK((one > third ? one : third) == 1.0f);
}

static void converted(void)
{
    CHECK((i16)minus == -2 && (i32)(one * 100000.7f) == 100000L && (u32)(big * 200.0f) == 3355443200ul);
    CHECK((u8)(one * 200.9f) == 200 && (u16)(one * 50000.0f) == 50000u && (i8)(minus * 40.0f) == -100);
    CHECK((float)seven == 7.0f && (float)below == -300.0f && (float)word == 50000.0f && (float)byte == 200.0f && (float)small == -7.0f);
    CHECK((float)far == -100000.0f && (float)most == 4000000000.0f);
    CHECK(seven * 1.5f == 10.5f && 1 / minus == -0.4f);
}

static void assigned(void)
{
    float f = seven, old;
    double d = 1.5;
    i16 n = 100;
    u8 b = 100;
    float all[4] = {1.0f, 2, -3.5, 0};
    u8 k;

    f += 0.5f;
    f *= 2;
    f -= seven;
    f /= 4;
    CHECK(f == 2.0f);
    old = f++;
    CHECK(old == 2.0f && f == 3.0f && --f == 2.0f && f-- == 2.0f && f == 1.0f);
    n *= 1.25;
    n += 0.9;
    b /= 3.0f;
    CHECK(n == 125 && b == 33);
    d = f = 2.25;
    CHECK(d == 2.25 && f == d);
    for (k = 0; k < 4; ++k)
        all[k] += k;
    CHECK(all[0] == 1.0f && all[1] == 3.0f && all[2] == -1.5f && all[3] == 3.0f);
}

struct body {
    float x, y;
    i16 weight;
    double speed;
};

static float energy(struct body b)
{
    return b.speed * b.speed * b.weight / 2;
}

static struct body moved(struct body b, float time)
{
    b.x += b.speed * time;
    b.y = -b.y;
    return b;
}

static double (*volatile through)(double);

static double half(double x)
{
    return x * 0.5;
}

static void passed(void)
{
    struct body b = {1.0f, 2.0f, 10, 3.0};

    CHECK(energy(b) == 45.0f);
    b = moved(b, 0.5f);
    CHECK(b.x == 2.5f && b.y == -2.0f && b.weight == 10);
    through = half;
    CHECK(through(b.x) == 1.25);
}

int main(void)
{
    arithmetic();
    compared();
    converted();
    assigned();
    passed();
    return 0;
}
