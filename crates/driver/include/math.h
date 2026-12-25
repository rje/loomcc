/* loomcc's <math.h>, in IEEE single precision. A program has the functions
 * that it calls, with a PVSnesLib project too. One call takes from some
 * hundred to some ten thousand cycles: what a game needs each frame belongs
 * in a table. */
#ifndef LOOMCC_MATH_H
#define LOOMCC_MATH_H

double acos(double x);
double asin(double x);
double atan(double x);
double atan2(double y, double x);
double ceil(double x);
double cos(double x);
double exp(double x);
double fabs(double x);
double floor(double x);
double fmax(double a, double b);
double fmin(double a, double b);
double fmod(double x, double y);
double frexp(double x, int *exponent);
double hypot(double x, double y);
double ldexp(double x, int exponent);
double log(double x);
double log10(double x);
double log2(double x);
double modf(double x, double *whole);
double pow(double x, double y);
double round(double x);
double sin(double x);
double sqrt(double x);
double tan(double x);
double trunc(double x);

#define acosf(x) ((float)acos(x))
#define asinf(x) ((float)asin(x))
#define atanf(x) ((float)atan(x))
#define atan2f(y, x) ((float)atan2(y, x))
#define ceilf(x) ((float)ceil(x))
#define cosf(x) ((float)cos(x))
#define expf(x) ((float)exp(x))
#define fabsf(x) ((float)fabs(x))
#define floorf(x) ((float)floor(x))
#define fmaxf(a, b) ((float)fmax(a, b))
#define fminf(a, b) ((float)fmin(a, b))
#define fmodf(x, y) ((float)fmod(x, y))
#define frexpf(x, exponent) ((float)frexp(x, exponent))
#define hypotf(x, y) ((float)hypot(x, y))
#define ldexpf(x, exponent) ((float)ldexp(x, exponent))
#define logf(x) ((float)log(x))
#define log10f(x) ((float)log10(x))
#define log2f(x) ((float)log2(x))
#define modff(x, whole) ((float)modf(x, (double *)(whole)))
#define powf(x, y) ((float)pow(x, y))
#define roundf(x) ((float)round(x))
#define sinf(x) ((float)sin(x))
#define sqrtf(x) ((float)sqrt(x))
#define tanf(x) ((float)tan(x))
#define truncf(x) ((float)trunc(x))

#define HUGE_VAL (1.0e300 * 1.0e300)
#define HUGE_VALF ((float)HUGE_VAL)
#define INFINITY HUGE_VALF
#define NAN ((float)(HUGE_VAL - HUGE_VAL))
#define isnan(x) ((x) != (x))
#define isinf(x) (fabs(x) > 3.40282347e+38)
#define isfinite(x) (fabs(x) <= 3.40282347e+38)

#define M_E 2.71828183
#define M_LN2 0.693147181
#define M_LN10 2.30258509
#define M_PI 3.14159265
#define M_PI_2 1.57079633
#define M_PI_4 0.785398163
#define M_SQRT2 1.41421356
#define M_SQRT1_2 0.707106781

#endif
