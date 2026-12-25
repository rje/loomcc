// The quotient and the remainder of the same two numbers, which one division
// gives: in both orders, apart from each other, and with changes in between.
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

static u8 text[12];
static u16 seen;

__attribute__((noinline)) static void digits(u8 *to, u16 n) {
  u8 k;
  for (k = 5; k--;) {
    to[k] = '0' + n % 10;
    n /= 10;
  }
}
__attribute__((noinline)) static void digits32(u8 *to, u32 n) {
  u8 k;
  for (k = 10; k--;) {
    to[k] = '0' + n % 10;
    n /= 10;
  }
}
__attribute__((noinline)) static u16 bcd(u16 n) { return n / 1000 << 12 | (n / 100 % 10) << 8 | (n / 10 % 10) << 4 | n % 10; }
__attribute__((noinline)) static u16 both(u16 n, u16 m) { return n / m ^ n % m << 3; }
__attribute__((noinline)) static i16 signed_both(i16 n, i16 m) { return n % m * 5 + n / m; }
__attribute__((noinline)) static u32 both32(u32 n, u32 m) { return n / m + (n % m << 7); }
__attribute__((noinline)) static i32 signed32(i32 n, i32 m) { return n / m - n % m * 3; }
__attribute__((noinline)) static u8 bytes(u8 n, u8 m) { return n / m + n % m * 2; }
__attribute__((noinline)) static i8 sbytes(i8 n, i8 m) { return n / m - n % m * 2; }
__attribute__((noinline)) static u16 left(u16 n) {
  u16 row = n / 12;
  return n - row * 12;
}
__attribute__((noinline)) static u16 where(u16 n) {
  u16 row = n / 12, column = n - row * 12;
  return row * 256 + column;
}
__attribute__((noinline)) static u16 changed(u16 n) {
  u16 q = n / 7;
  n += q;
  seen = q;
  return n % 7;
}
__attribute__((noinline)) static u16 itself(u16 n, u16 m) {
  n = n / m;
  return n % m;
}
__attribute__((noinline)) static u16 used_between(u16 n) {
  u16 r = n % 9;
  seen = n + r;
  n = n / 9;
  return n * 16 + r;
}
__attribute__((noinline)) static u16 three(u16 n, u8 *to) {
  *to = n / 10;
  to[1] = n % 10;
  to[2] = n / 10;
  return n % 10 == 3;
}
__attribute__((noinline)) static u16 to_test(u16 n) {
  seen = n / 6;
  if (n % 6) return 1;
  return 2;
}
__attribute__((noinline)) static u16 by_256(u16 n) { return n / 256 + n % 256; }
__attribute__((noinline)) static i16 by_16(i16 n) { return n / 16 * 100 + n % 16; }
__attribute__((noinline)) static u16 index(const u16 *of, u16 n) { return of[n / 5] + of[n % 5]; }

int main(void) {
  static const u16 of[5] = {10, 200, 3000, 4, 50000u};
  digits(text, 60427u);
  CHECK(text[0] == '6' && text[1] == '0' && text[2] == '4' && text[3] == '2' && text[4] == '7');
  digits32(text, 4294967291ul);
  CHECK(text[0] == '4' && text[1] == '2' && text[2] == '9' && text[5] == '6' && text[8] == '9' && text[9] == '1');
  digits32(text, 80017ul);
  CHECK(text[0] == '0' && text[5] == '8' && text[6] == '0' && text[8] == '1' && text[9] == '7');
  CHECK(bcd(9075) == 0x9075 && bcd(3) == 3);
  CHECK(both(50000u, 300) == (166 ^ 200 << 3) && both(77, 7) == 11 && both(5, 60000u) == 40 && both(65535u, 255) == 257);
  CHECK(signed_both(-1000, 7) == -6 * 5 - 142 && signed_both(1000, -300) == 100 * 5 - 3 && signed_both(-9, -2) == -5 + 4);
  CHECK(both32(1000000ul, 777) == 1287 + (1ul << 7) && both32(0xfffffffful, 0x10001ul) == 0xffff);
  CHECK(both32(123456789ul, 100000ul) == 1234 + (56789ul << 7));
  CHECK(signed32(-1000000l, 777) == -1287 + 3 && signed32(70000l, -9) == -7777 - 7 * 3);
  CHECK(bytes(200, 7) == 28 + 8 && bytes(3, 200) == 6 && sbytes(-100, 7) == -14 + 4 && sbytes(100, -7) == -14 - 4);
  CHECK(left(1000) == 4 && left(11) == 11 && where(1000) == 83 * 256 + 4 && where(65535u) == (u16)(5461u * 256 + 3));
  CHECK(changed(100) == (100 + 14) % 7 && seen == 14);
  CHECK(itself(1000, 7) == 142 % 7);
  CHECK(used_between(100) == 11 * 16 + 1 && seen == 101);
  CHECK(three(123, text) == 1 && text[0] == 12 && text[1] == 3 && text[2] == 12);
  CHECK(to_test(36) == 2 && seen == 6 && to_test(37) == 1);
  CHECK(by_256(0x1234) == 0x46 && by_16(-100) == -604 && by_16(100) == 604);
  CHECK(index(of, 23) == (u16)(50000u + 4) && index(of, 9) == (u16)(200 + 50000u));
  return 0;
}
