// C23's declarations: enums with a type, constexpr, auto, bool, true, nullptr.
// loomcc-do: run
// loomcc-int: 16
#include "loomcc-test.h"

enum state : u8 { IDLE, WALK, JUMP = 200 };
enum wide : u32 { SMALL = 1, BIG = 0x12345678 };
enum plain { P1 = 1, P2 };
struct actor {
  enum state now, next;
  bool on;
  enum plain p;
};
_Static_assert(sizeof(enum state) == 1 && sizeof(struct actor) == 6 && sizeof(enum wide) == 4);
static_assert(sizeof(BIG) == 4 && sizeof(enum plain) == 2);

constexpr double GRAVITY = 0.35;
constexpr u8 COUNT = 5;
constexpr auto LIMIT = 70000L;
static int list[COUNT];
static const u16 table[] = {(u16)(1.5 * 256), (u16)(GRAVITY * 256), COUNT * 2};
#define FIX(x) ((i16)((x) * 256))
#define max(a, b) ({ __auto_type a_ = (a); __auto_type b_ = (b); a_ > b_ ? a_ : b_; })

__attribute__((noinline)) static u8 step(struct actor *a) {
  switch (a->now) {
  case IDLE: a->next = WALK; break;
  case WALK: a->next = JUMP; break;
  case JUMP: a->next = IDLE; break;
  }
  a->on = a->next;
  return a->next;
}
__attribute__((noinline)) static i16 fall(i16 v) {
  if (v > FIX(4.25)) return FIX(-0.5);
  return v + FIX(GRAVITY);
}
__attribute__((noinline)) static const char *name(int k) { return k ? "x" : nullptr; }
static u16 calls;
static u16 next(void) { return ++calls; }

int main(void) {
  struct actor a = {WALK, IDLE, false, P2};
  constexpr int local = 3 * COUNT;
  int sized[local];
  CHECK(step(&a) == 200 && a.on == true && a.now == WALK && a.p == P2);
  a.now = JUMP;
  CHECK(step(&a) == 0 && !a.on);
  enum wide w = BIG;
  CHECK(w == 0x12345678 && w > SMALL);
  CHECK(fall(1088) == 1177 && fall(1089) == -128);
  CHECK(table[0] == 384 && table[1] == 89 && table[2] == 10);
  CHECK(sizeof list == 10 && sizeof sized == 30 && LIMIT == 70000);
  CHECK(FIX(2.5) > 639 && 2.5 > 2 && !(0.5 > 1) && !0.0 && (int)1e4 == 10000);
  auto n = next();
  auto l = 70000L;
  auto p = list;
  auto c = COUNT;
  CHECK(calls == 1 && n == 1 && sizeof l == 4 && sizeof p == 4 && sizeof c == 1);
  CHECK(max(next(), 1) == 2 && calls == 2);
  CHECK(name(0) == nullptr && name(1)[0] == 'x');
  const u8 *q = &COUNT;
  CHECK(*q == 5);
  bool b = 256;
  CHECK(b == 1);
  return 0;
}
