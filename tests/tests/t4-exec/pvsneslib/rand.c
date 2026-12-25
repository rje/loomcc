/* rand gives PVSnesLib's numbers. Without optimisation the library's runs,
   otherwise loomcc's own. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-skip-mode: ir own host16
#include "loomcc-test.h"

void srand(u16 seed);
u16 rand(void);

static u16 next(u16 s)
{
    return s / 2 + ((s ^ s / 4 ^ s / 8 ^ s / 32) & 1 ? 0x8000 : 0);
}

int main(void)
{
    u16 k, s = 0xace1;

    srand(0);
    for (k = 0; k < 300; ++k) {
        s = next(s);
        CHECK(rand() == s);
    }
    srand(77);
    CHECK(rand() == next(77));
    CHECK((rand() & 7) == (next(next(77)) & 7));
    return 0;
}
