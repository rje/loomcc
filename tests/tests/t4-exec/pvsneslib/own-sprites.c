/* A program's own functions are not taken for PVSnesLib's of the same name. */
// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
#include "loomcc-test.h"

extern u8 oamMemory[];
static u16 calls;

void oamSetXY(u16 id, u16 x, u16 y)
{
    calls += id + x + y;
}
void oamFlip(u16 id, u8 h, u8 v);

int main(void)
{
    void (*flip)(u16, u8, u8) = oamFlip;

    oamSetXY(1, 2, 3);
    CHECK(calls == 6);
    oamFlip(1, 2, 3);
    flip(4, 5, 6);
    CHECK(calls == 6 + 600 + 1500);
    return 0;
}

void oamFlip(u16 id, u8 h, u8 v)
{
    calls += (id + h + v) * 100;
}
