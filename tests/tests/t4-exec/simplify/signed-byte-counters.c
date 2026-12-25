// loomcc-do: run
// loomcc-int: 16
// Loops counted by s8 variables: up, down, to the ends of the type, over them
// (the counter wraps), against constants and other variables, and changed in
// the middle.
#include "loomcc-test.h"
typedef signed char s8;
typedef short s16;
u16 table[300];
volatile u8 seen;

u16 up(void) { s8 i; u16 t = 0; for (i = 0; i < 13; i++) t += table[i]; return t; }
u16 down(void) { s8 i; u16 t = 0; for (i = 12; i >= 0; i--) t = t * 2 + table[i]; return t; }
u16 below_zero(void) { s8 i; u16 t = 0; for (i = -5; i < 5; i++) t += table[i + 5] * (i + 6); return t; }
u16 down_below(void) { s8 i; u16 t = 0; for (i = 3; i > -4; i -= 2) t = t * 10 + table[i + 4]; return t; }
u16 to_the_top(void) { s8 i; u16 n = 0; for (i = 100; i > 0; i++) n += table[i]; return n + (i == -128) * 1000; }
u16 to_the_bottom(void) { s8 i; u16 n = 0; for (i = -100; i < 0; i--) n++; return n * 2 + (i == 127); }
u16 up_to_most(void) { s8 i; u16 n = 0; for (i = 120; i != 127; i++) n += table[i]; return n; }
u16 all_round(void) { s8 i = -128; u16 n = 0; do { n += table[i + 128]; i++; } while (i != -128); return n; }
u16 until(s8 n) { s8 i; u16 t = 0; for (i = 0; i < n; i++) t += table[i]; return t; }
u16 from(s8 i) { u16 t = 0; for (; i < 4; i++) t += table[i + 128]; return t; }
u16 until_byte(u8 n) { s8 i; u16 t = 0; for (i = 0; i < n && t < 5000; i++) t += table[i + 128]; return t; }
u16 skips(void) { s8 i; u16 t = 0; for (i = 0; i < 40; i++) { if (table[i] == 5) i += 6; t += i; } return t; }
u16 as_unsigned(void) { s8 i; u16 t = 0; for (i = -3; i < 3; i++) { seen = (u8)i; t += (u8)i; t += seen; } return t; }
u16 nested(void) { s8 r, c; u16 t = 0; for (r = -2; r <= 2; r++) for (c = r; c <= 2; c++) t = t * 3 + r * c; return t; }
u16 compared(void) { s8 i, j; u16 t = 0; for (i = 0, j = 20; i < j; i++, j--) t += table[j] - table[i]; return t * 100 + i; }
u16 with_word(s16 n) { s8 i; u16 t = 0; for (i = -2; i < n; i++) if (++t == 300) break; return t; }

int main(void) {
    u16 i, t;
    for (i = 0; i < 300; i++) table[i] = i;
    CHECK(up() == 78);
    for (i = 13, t = 0; i--; ) t = t * 2 + i;
    CHECK(down() == t);
    CHECK(below_zero() == 330);
    CHECK(down_below() == 7531);
    CHECK(to_the_top() == 3178 + 1000);
    CHECK(to_the_bottom() == 29 * 2 + 1);
    CHECK(up_to_most() == 861);
    CHECK(all_round() == 32640);
    CHECK(until(5) == 10 && until(-3) == 0 && until(127) == 8001);
    CHECK(from(2) == 130 + 131 && from(-128) == 8646 && from(100) == 0);
    CHECK(until_byte(3) == 128 + 129 + 130);
    CHECK(until_byte(200) >= 5000);
    CHECK(skips() == 11 + 780 - (5 + 6 + 7 + 8 + 9 + 10 + 11));
    CHECK(as_unsigned() == 2 * (253 + 254 + 255 + 3));
    for (i = 0, t = 0; i < 5; i++) { u16 k; for (k = i; k < 5; k++) t = t * 3 + (i - 2) * (k - 2); }
    CHECK(nested() == t);
    CHECK(compared() == (20 + 18 + 16 + 14 + 12 + 10 + 8 + 6 + 4 + 2) * 100 + 10);
    CHECK(with_word(5) == 7 && with_word(200) == 300 && with_word(-7) == 0);
    return 0;
}
