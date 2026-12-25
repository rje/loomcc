/* <math.h>: near enough, and exact where it can be. */
// loomcc-do: run
// loomcc-int: 16
#include "loomcc-test.h"
#include <float.h>
#include <math.h>

volatile float two = 2.0f, half = 0.5f, angle = 1.0f, minus = -2.75f;

static u8 near(float a, float b)
{
    return fabsf(a - b) <= fabsf(b) * 1.0e-6f;
}

/* The program's own takes the place of the one in <math.h>. */
double hypot(double x, double y)
{
    return x + y;
}

int main(void)
{
    double whole;
    int n;

    CHECK(sqrtf(two) == 1.41421354f && sqrtf(1.0e6f * two / two) == 1000.0f);
    CHECK(floorf(minus) == -3.0f && ceilf(minus) == -2.0f && truncf(minus) == -2.0f && roundf(minus) == -3.0f);
    CHECK(floorf(half) == 0.0f && ceilf(half) == 1.0f && roundf(half) == 1.0f && floorf(two) == 2.0f);
    CHECK(modf(minus, &whole) == -0.75 && whole == -2.0);
    CHECK(fmodf(minus, two) == -0.75f && fmodf(100.5f * two, 7.0f) == 5.0f);
    CHECK(frexpf(minus, &n) == -0.6875f && n == 2 && ldexpf(minus, 3) == -22.0f);
    CHECK(near(sinf(angle), 0.841470985f) && near(cosf(angle), 0.540302306f) && near(tanf(angle), 1.55740772f));
    CHECK(near(sinf(angle * 100.0f), -0.506365641f) && near(cosf(-angle * 3.0f), -0.989992497f));
    CHECK(near(atan2f(two, minus), 2.51279637f) && near(atanf(half), 0.463647609f));
    CHECK(near(asinf(half), 0.523598776f) && near(acosf(half), 1.04719755f));
    CHECK(near(expf(angle), 2.71828183f) && near(logf(two), 0.693147181f) && near(log10f(two), 0.301029996f));
    CHECK(powf(two, 10) == 1024.0f && powf(two, -2.0f) == 0.25f && near(powf(two, half), 1.41421356f) && powf(minus, 2) == 7.5625f);
    CHECK(fmaxf(two, half) == 2.0f && fminf(two, half) == 0.5f && hypotf(two, half) == 2.5f);
    CHECK(isinf(two * FLT_MAX) && isnan(sqrtf(minus)) && isfinite(two) && !isnan(two) && isnan(NAN) && isinf(INFINITY));
    return 0;
}
