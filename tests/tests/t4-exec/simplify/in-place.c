// loomcc-do: run
// loomcc-int: 16
// Steps and shifts that the CPU can do in memory, alone and where the new
// value, its sign, its zero or its carry is looked at afterwards; and bytes
// widened where only the low half counts.
#include "loomcc-test.h"
typedef short s16;

u16 word, words[4];
u8 byte, bytes[4];
s16 sign;
volatile u16 watched;
u16 calls, seen;

static __attribute__((noinline)) void look(u16 v) { calls++; seen = v; }

static __attribute__((noinline)) u16 step_and_use(void) { word++; return word; }
static __attribute__((noinline)) void step_and_test(void) { if (++word == 0) look(1); if (--sign < 0) look(2); }
static __attribute__((noinline)) void step_at(u16 i) { words[i]++; bytes[i]--; words[i + 1] <<= 1; bytes[i + 1] >>= 1; }
static __attribute__((noinline)) void step_twice(void) { word += 2; byte += 3; watched++; watched <<= 1; }
static __attribute__((noinline)) u16 post(u16 n) { u16 old = word; word = old + 1; return old + n; }
static __attribute__((noinline)) u8 low(u8 a, u8 b) { return (u8)((a + b) ^ (a << 1)); }
static __attribute__((noinline)) u16 high_too(u8 a, u8 b) { return (u16)((a + b) ^ (a << 1)); }
static __attribute__((noinline)) u16 count_down(u8 n) { u16 k = 0; do { k++; byte--; } while (--n); return k; }

int main(void)
{
    word = 0x00ff; CHECK(step_and_use() == 0x100 && word == 0x100);
    word = 0xffff; sign = 0; step_and_test(); CHECK(calls == 2 && seen == 2 && word == 0 && sign == -1);
    word = 5; sign = 5; step_and_test(); CHECK(calls == 2 && word == 6 && sign == 4);
    words[1] = 0xffff; words[2] = 0x8001; bytes[0] = 7; bytes[1] = 0; bytes[2] = 0x81; bytes[3] = 9;
    step_at(1);
    CHECK(words[1] == 0 && words[2] == 2 && words[0] == 0 && words[3] == 0);
    CHECK(bytes[0] == 7 && bytes[1] == 0xff && bytes[2] == 0x40 && bytes[3] == 9);
    word = 0xfffe; byte = 0xfe; watched = 3; step_twice(); CHECK(word == 0 && byte == 1 && watched == 8);
    word = 10; CHECK(post(5) == 15 && word == 11);
    CHECK(low(200, 100) == (u8)(44 ^ 144)); CHECK(high_too(200, 100) == (300 ^ 400));
    byte = 3; CHECK(count_down(5) == 5 && byte == 0xfe);
    return 0;
}
