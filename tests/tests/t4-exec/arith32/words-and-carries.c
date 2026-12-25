// Words and constants added to long numbers in every kind of place: the carry
// goes on to the high word, up or down, or does not.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

struct thing {
  i32 x, y;
  i16 dx, dy;
};
static u32 count, row[4];
static i32 place;
static struct thing thing, things[3];
static const i16 words[] = {0, 1, -1, 0x7fff, -0x7fff - 1, 0x1234, -0x1234, 0x100, -0x100};
static const u32 longs[] = {0, 1, 0xfffful, 0x10000ul, 0x1fffful, 0x7ffffffful, 0x80000000ul, 0xffffffffful & 0xfffffffful, 0xffff0000ul, 0x12345678ul, 0x8000ul, 0xffff8000ul};

__attribute__((noinline)) static void add(u16 v) { count += v; }
__attribute__((noinline)) static void take(u16 v) { count -= v; }
__attribute__((noinline)) static void add_s(i16 v) { place += v; }
__attribute__((noinline)) static void take_s(i16 v) { place -= v; }
__attribute__((noinline)) static void add_b(u8 v) { count += v; }
__attribute__((noinline)) static void add_sb(i8 v) { place += v; }
__attribute__((noinline)) static void take_sb(i8 v) { place -= v; }
__attribute__((noinline)) static u32 sum(u32 a, u16 v) { return a + v; }
__attribute__((noinline)) static u32 rest(u32 a, u16 v) { return a - v; }
__attribute__((noinline)) static i32 sum_s(i32 a, i16 v) { return v + a; }
__attribute__((noinline)) static i32 rest_s(i32 a, i16 v) { return a - v; }
__attribute__((noinline)) static i32 less(i16 v, i32 a) { return v - a; }
__attribute__((noinline)) static void at(u8 k, u16 v) { row[k] += v; }
__attribute__((noinline)) static void at_less(u8 k, i16 v) { row[k] -= v; }
__attribute__((noinline)) static void by_pointer(u32 *p, i16 v) { *p += v; }
__attribute__((noinline)) static void more_by_pointer(u32 *p, u16 v) { *p += v; }
__attribute__((noinline)) static void one_more(void) { count++; }
__attribute__((noinline)) static void one_less(void) { count--; }
__attribute__((noinline)) static void one_at(u8 k) { row[k]++; }
__attribute__((noinline)) static void step(void) {
  count += 300;
  place -= 300;
}
__attribute__((noinline)) static void high(void) {
  count += 0x30000ul;
  place -= 0x10000ul;
}
__attribute__((noinline)) static void both(void) { count += 0x12345678ul; }
__attribute__((noinline)) static void move(struct thing *t) {
  t->x += t->dx;
  t->y += t->dy;
}
__attribute__((noinline)) static void move_it(void) {
  thing.x += thing.dx;
  thing.y -= thing.dy;
}
__attribute__((noinline)) static u32 total(const u16 *of, u8 n) {
  u32 s = 0;
  while (n--) s += *of++;
  return s;
}
__attribute__((noinline)) static i32 balance(const i16 *of, u8 n) {
  i32 s = 5;
  u8 k;
  for (k = 0; k < n; k++) s -= of[k];
  return s;
}
__attribute__((noinline)) static u32 kept(u16 v) {
  u32 w = v;
  count += w;
  return w << 1;
}
__attribute__((noinline)) static u32 after(u16 v) {
  u32 w = v;
  v = 7;
  count += v;
  return count + w;
}

int main(void) {
  u8 i, k;
  for (i = 0; i < sizeof longs / sizeof *longs; i++)
    for (k = 0; k < sizeof words / sizeof *words; k++) {
      u32 a = longs[i], z = (u16)words[k], s = words[k];
      if (words[k] < 0) CHECK(s >> 16 == 0xffff);
      count = place = a;
      add(z);
      CHECK(count - a == z && count == sum(a, z));
      count = a;
      take(z);
      CHECK(a - count == z && count == rest(a, z));
      add_s(s);
      CHECK((u32)place - a == s && place == sum_s(a, s));
      place = a;
      take_s(s);
      CHECK(a - (u32)place == s && place == rest_s(a, s) && less(s, a) == -place);
      row[2] = a;
      at(2, z);
      CHECK(row[2] - a == z);
      at_less(2, s);
      CHECK(row[2] - a == z - s);
      row[1] = a;
      by_pointer(row + 1, s);
      CHECK(row[1] - a == s);
      more_by_pointer(row + 1, z);
      CHECK(row[1] - a == s + z && row[0] == 0 && row[3] == 0);
      count = place = a;
      add_b(z);
      add_sb(s);
      CHECK(count - a == (z & 255) && (u32)place - a == (u32)(i32)(i8)s);
      take_sb(s);
      CHECK(place == (i32)a);
      thing.x = thing.y = things[1].x = things[1].y = a;
      thing.dx = thing.dy = things[1].dx = things[1].dy = s;
      move_it();
      move(things + 1);
      CHECK((u32)thing.x - a == s && a - (u32)thing.y == s && things[1].x == thing.x && things[1].y == thing.x);
    }
  for (i = 0; i < sizeof longs / sizeof *longs; i++) {
    u32 a = longs[i];
    count = place = row[3] = a;
    one_more();
    CHECK(count - a == 1);
    one_less();
    one_less();
    CHECK(a - count == 1);
    one_at(3);
    CHECK(row[3] - a == 1);
    count = a;
    step();
    CHECK(count - a == 300 && a - (u32)place == 300);
    count = place = a;
    high();
    CHECK(count - a == 0x30000ul && a - (u32)place == 0x10000ul);
    count = a;
    both();
    CHECK(count - a == 0x12345678ul);
  }
  CHECK(total((const u16 *)words, 9) == 0x7ffful + 0x8000 + 0x1234 + 0xedcc + 1 + 0xffff + 0x100 + 0xff00);
  CHECK(balance(words, 9) == 5 + 1);
  count = 0xffffffful;
  CHECK(kept(0xffff) == 0x1fffeul && count == 0x1000fffeul && after(0xf000) == 0x1000fffeul + 7 + 0xf000);
  return 0;
}
