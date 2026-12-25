// Comparisons behind a comparison of the same values, which leaves less to ask.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

#define ALL(a, b) ((a < b) | (a <= b) << 1 | (a > b) << 2 | (a >= b) << 3 | (a == b) << 4 | (a != b) << 5 | (b < a) << 6 | (b >= a) << 7)
#define EDGES(x, k) ((x < k) | (x <= k - 1) << 1 | (x > k) << 2 | (x > 0) << 3 | (x >= 1) << 4 | (x == k) << 5 | (x != 0) << 6 | (x < k + 2) << 7 | (x > k - 2) << 8 | (x == 0) << 9 | (x <= -1) << 10)
#define ONE(T, N, O)                                                              \
  __attribute__((noinline)) static u16 N##_two(T a, T b) {                        \
    if (a O b) return ALL(a, b) + 256;                                            \
    return ALL(a, b);                                                             \
  }                                                                               \
  __attribute__((noinline)) static u16 N##_one(T x) {                             \
    if (x O 5) return EDGES(x, 5) + 0x4000;                                       \
    return EDGES(x, 5);                                                           \
  }                                                                               \
  __attribute__((noinline)) static u16 N##_zero(T x) {                            \
    if (x O 0) return EDGES(x, 0) + 0x4000;                                       \
    return EDGES(x, 0);                                                           \
  }                                                                               \
  __attribute__((noinline)) static u8 N##_way(T a, T b) {                         \
    if (a O b) return 1;                                                          \
    if (b < a) return 2;                                                          \
    if (a < b) return 3;                                                          \
    return a == b ? 4 : 5;                                                        \
  }                                                                               \
  __attribute__((noinline)) static u8 N##_const(T a) {                            \
    if (a O 3) return a < 2 ? 1 : a == 3 ? 2 : 3;                                 \
    if (a > 2) return a > 3 ? 4 : 5;                                              \
    return a < 0 ? 6 : a >= 2 ? 7 : a > 0 ? 8 : 9;                                \
  }                                                                               \
  static void N(void) {                                                           \
    static const i32 v[] = {0, 1, 2, 3, 4, 5, 6, 127, 128, 255, 0x7fff, -1, -2, -128, -32767 - 1}; \
    u8 i, k;                                                                      \
    for (i = 0; i < 15; i++) {                                                    \
      volatile T a = v[i];                                                        \
      for (k = 0; k < 15; k++) {                                                  \
        volatile T b = v[k];                                                      \
        CHECK(N##_two(a, b) == ALL(a, b) + ((a O b) ? 256 : 0));                  \
        CHECK(N##_way(a, b) == ((a O b) ? 1 : b < a ? 2 : a < b ? 3 : 4));        \
      }                                                                           \
      CHECK(N##_one(a) == EDGES(a, 5) + ((a O 5) ? 0x4000 : 0));                  \
      CHECK(N##_zero(a) == EDGES(a, 0) + ((a O 0) ? 0x4000 : 0));                 \
      CHECK(N##_const(a) == ((a O 3) ? (a < 2 ? 1 : a == 3 ? 2 : 3) : a > 2 ? (a > 3 ? 4 : 5) : a < 0 ? 6 : a >= 2 ? 7 : a > 0 ? 8 : 9)); \
    }                                                                             \
  }
#define SIX(T) ONE(T, T##_lt, <) ONE(T, T##_le, <=) ONE(T, T##_gt, >) ONE(T, T##_ge, >=) ONE(T, T##_eq, ==) ONE(T, T##_ne, !=)
#define RUN(T) T##_lt(), T##_le(), T##_gt(), T##_ge(), T##_eq(), T##_ne()
SIX(i16) SIX(u16) SIX(i8) SIX(u8) SIX(i32)

// The value changes between the two questions.
__attribute__((noinline)) static i16 toward(i16 v, i16 to, i16 by) {
  if (v < to) {
    v += by;
    if (v > to) v = to;
  } else if (v > to) {
    v -= by;
    if (v < to) v = to;
  }
  return v;
}
__attribute__((noinline)) static u8 stepped(i16 v) {
  u8 n = 0;
  if (v < 10) {
    while (v < 10) v += 3, n++;
    if (v < 11) return n;
  }
  return n + 100;
}

int main(void) {
  RUN(i16), RUN(u16), RUN(i8), RUN(u8), RUN(i32);
  CHECK(toward(5, 9, 3) == 8 && toward(8, 9, 3) == 9 && toward(9, 9, 3) == 9 && toward(11, 9, 3) == 9 && toward(20, 9, 3) == 17);
  CHECK(toward(-5, -9, 3) == -8 && toward(-32000, 32000, 5) == -31995);
  CHECK(stepped(1) == 3 && stepped(0) == 104 && stepped(10) == 100 && stepped(50) == 100);
  return 0;
}
