// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16 tcc-rom
// Loops that fill and copy bytes go two at a time, where that is the same.
#include "loomcc-test.h"
typedef unsigned char u8;
typedef unsigned short u16;

u8 a[260], b[260], c[260];
u8 guard = 0x5a;

static void clean(void) {
    u16 i;
    for (i = 0; i < 260; i++) {
        a[i] = (u8)(i * 7 + 3);
        b[i] = (u8)(i * 13 + 1);
        c[i] = 0xee;
    }
}

void fill(u8 v) { u8 i; for (i = 0; i < 200; i++) c[i] = v; }
void fill_odd(u8 v) { u8 i; for (i = 0; i < 199; i++) c[i] = v; }
void fill_all(void) { u16 i; for (i = 0; i < 256; i++) c[i] = 0x81; }
void fill_down(void) { u8 i; for (i = 40; i > 0; i--) c[i] = 0x33; }
void fill_twos(void) { u8 i; for (i = 0; i < 40; i += 2) c[i] = 0x44; }
void fill_part(void) { u8 i; for (i = 3; i < 13; i++) c[i + 1] = 0; }
void copy(void) { u8 i; for (i = 0; i < 128; i++) c[i] = a[i]; }
void two(void) { u8 i; for (i = 0; i < 64; i++) { c[i] = a[i]; b[i] = 9; } }
void swap(void) { u8 i, t; for (i = 0; i < 32; i++) { t = a[i]; a[i] = b[i]; b[i] = t; } }
// Each byte comes from the one before it: one at a time.
void smear(void) { u8 i; for (i = 0; i < 20; i++) c[i + 1] = c[i]; }
void slide(void) { u8 i; for (i = 0; i < 20; i++) c[i] = c[i + 1]; }
void through(u8 *to, const u8 *from) { u8 i; for (i = 0; i < 20; i++) to[i] = from[i]; }
void numbers(void) { u8 i; for (i = 0; i < 20; i++) c[i] = i; }
u8 last(void) { u8 i, t = 0; for (i = 0; i < 20; i++) { t = a[i]; c[i] = t; } return t; }
u8 where(void) { u8 i; for (i = 2; i < 20; i++) c[i] = 1; return i; }

static u8 all(u16 from, u16 to, u8 v) {
    u16 i;
    for (i = from; i < to; i++) if (c[i] != v) return 0;
    return 1;
}

int main(void) {
    u16 i;
    u8 ok;
    clean(); fill(0x9c); CHECK(all(0, 200, 0x9c)); CHECK(all(200, 260, 0xee));
    clean(); fill_odd(0x17); CHECK(all(0, 199, 0x17)); CHECK(all(199, 260, 0xee));
    clean(); fill_all(); CHECK(all(0, 256, 0x81)); CHECK(all(256, 260, 0xee));
    clean(); fill_down(); CHECK(c[0] == 0xee); CHECK(all(1, 41, 0x33)); CHECK(c[41] == 0xee);
    clean(); fill_twos();
    for (ok = 1, i = 0; i < 40; i += 2) if (c[i] != 0x44 || c[i + 1] != 0xee) ok = 0;
    CHECK(ok);
    clean(); fill_part(); CHECK(c[3] == 0xee); CHECK(all(4, 14, 0)); CHECK(c[14] == 0xee);
    clean(); copy();
    for (ok = 1, i = 0; i < 128; i++) if (c[i] != (u8)(i * 7 + 3)) ok = 0;
    CHECK(ok); CHECK(c[128] == 0xee);
    clean(); two();
    for (ok = 1, i = 0; i < 64; i++) if (c[i] != (u8)(i * 7 + 3) || b[i] != 9) ok = 0;
    CHECK(ok); CHECK(c[64] == 0xee); CHECK(b[64] == (u8)(64 * 13 + 1));
    clean(); swap();
    for (ok = 1, i = 0; i < 32; i++) if (b[i] != (u8)(i * 7 + 3) || a[i] != (u8)(i * 13 + 1)) ok = 0;
    CHECK(ok); CHECK(a[32] == (u8)(32 * 7 + 3));
    clean(); c[0] = 5; smear(); CHECK(all(0, 21, 5)); CHECK(c[21] == 0xee);
    clean(); numbers(); slide();
    for (ok = 1, i = 0; i < 19; i++) if (c[i] != i + 1) ok = 0;
    CHECK(ok); CHECK(c[19] == 0xee);
    clean(); c[0] = 6; through(c + 1, c); CHECK(all(0, 21, 6)); CHECK(c[21] == 0xee);
    clean(); through(c, a); CHECK(c[0] == 3); CHECK(c[19] == (u8)(19 * 7 + 3)); CHECK(c[20] == 0xee);
    clean(); CHECK(last() == (u8)(19 * 7 + 3));
    clean(); CHECK(where() == 20); CHECK(c[1] == 0xee); CHECK(all(2, 20, 1)); CHECK(c[20] == 0xee);
    CHECK(guard == 0x5a);
    return 0;
}
