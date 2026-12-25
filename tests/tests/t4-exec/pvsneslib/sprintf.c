/* sprintf against text that is known. Without optimisation the one of
   PVSnesLib runs, otherwise loomcc's own. (PVSnesLib's, built by 816-tcc,
   prints the lower half of a long.) */
// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir own host16
#include "loomcc-test.h"

int sprintf(char *to, const char *f, ...);

static char buf[80];

static int is(int n, const char *want)
{
    int k = 0;

    while (want[k] && buf[k] == want[k])
        ++k;
    return n == k && !want[k] && !buf[k];
}

int score = 1234;
u32 far_away = 4000000000UL;
char *name = "LOOM";

int main(void)
{
    CHECK(is(sprintf(buf, "SCORE %05d", score), "SCORE 01234"));
    CHECK(is(sprintf(buf, "%d|%5d|%-5d|", -score, score, score), "-1234| 1234|1234 |"));
    CHECK(is(sprintf(buf, "%d %d %u", -32767 - 1, 0, 65535U), "-32768 0 65535"));
#if defined __loomcc__ && defined __OPTIMIZE__
    CHECK(is(sprintf(buf, "%lu %ld", far_away, far_away), "4000000000 -294967296"));
    CHECK(is(sprintf(buf, "%lu %lu %lu", 65536UL, 99999999UL, 100000000UL), "65536 99999999 100000000"));
    CHECK(is(sprintf(buf, "%lx %hhd", 0x12345678UL, 0x1ff), "12345678 -1"));
#endif
    CHECK(is(sprintf(buf, "%x %X %04x %#x", 0xbeef, 0xbeef, 0x2a, 255), "beef BEEF 002a 0xff"));
    CHECK(is(sprintf(buf, "%o %+d % d", 8, 5, 5), "10 +5  5"));
    CHECK(is(sprintf(buf, "%s, %8s, %-8s, %.2s.", name, name, name, name), "LOOM,     LOOM, LOOM    , LO."));
    CHECK(is(sprintf(buf, "%c%c 100%%", 'o', 'k'), "ok 100%"));
    CHECK(is(sprintf(buf, "%*d %.3d", 6, 42, 7), "    42 007"));
    CHECK(is(sprintf(buf, "%s", ""), ""));
    return 0;
}
