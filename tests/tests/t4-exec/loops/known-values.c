// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16 tcc-rom
// What is known of a counter, a byte or a tested value, and small structures
// copied from one place of an array to another.
#include "loomcc-test.h"
typedef unsigned char u8;
typedef unsigned short u16;
typedef struct { u8 cost, cell; } node;
typedef struct { u16 a; u8 b, c, d; } five;
typedef struct { u8 r, g, b; } three;

const u16 shapes[4] = {0x0f00, 0x2222, 0x8c40, 0x8001};
u8 grid[8][8], map[16][16], oam[544];
node heap[16];
five fives[6];
three threes[7];
u16 hits;
signed char sx, sy;

// A bit chosen by two counters.
u16 cells(u8 k) {
    u16 n = 0;
    u8 row, col;
    for (row = 0; row < 4; row++)
        for (col = 0; col < 4; col++)
            if (shapes[k] & 1u << (row * 4 + col)) n = n * 3 + row * 4 + col;
    return n;
}
u16 cells_down(u16 s) {
    u16 n = 0;
    u8 i;
    for (i = 15; i != 0; i--) if (s & 1u << i) n += i;
    return n;
}
u16 cells_signed(u16 s) {
    u16 n = 0;
    signed char i;
    for (i = 15; i >= 0; i--) if (s >> i & 1) n = n * 2 + i;
    return n;
}
u16 cells_ne(u16 s) {
    u16 n = 0;
    u8 i;
    for (i = 0; i != 16; i += 2) if (s & 1u << i) n += 1u << i >> 1;
    return n;
}
// The value after the loop is the one past the last.
u16 after(void) { u8 i; for (i = 0; i < 12; i++) hits += i; return (u16)(1u << i); }

u8 kind(u8 v) {
    u8 k;
    if (v < 10) k = 0; else if (v < 20) k = 1; else k = 2;
    if (k == 0) hits += 1;
    if (k == 1) hits += 10; else if (k) hits += 100;
    return k;
}
void high_bits(u8 s, u8 bits) {
    u16 at = 512 + (s >> 2);
    oam[at] = (u8)((oam[at] & ~(3 << ((s & 3) * 2))) | bits << ((s & 3) * 2));
}
u8 tile(u8 x, u8 y) { return map[y >> 4][x >> 4]; }
u8 tile_s(void) { return map[(sy >> 4) + 8][(sx >> 4) + 8]; }
u16 alike(void) {
    u16 n = 0;
    u8 x, y;
    for (y = 0; y < 8; y++) for (x = 0; x < 7; x++) if (grid[y][x] == grid[y][x + 1]) n++;
    return n;
}

void move2(u8 i, u8 j) { heap[i] = heap[j]; }
void move5(u8 i, u8 j) { fives[i] = fives[j]; }
void move3(u8 i, u8 j) { threes[i] = threes[j]; }
void swap2(u8 i, u8 j) { node t = heap[i]; heap[i] = heap[j]; heap[j] = t; }
void swap5(u8 i, u8 j) { five t = fives[i]; fives[i] = fives[j]; fives[j] = t; }
void rot3(void) { three t = threes[0]; u8 i; for (i = 0; i < 6; i++) threes[i] = threes[i + 1]; threes[6] = t; }
u16 sift(void) {
    u8 i;
    u16 s = 0;
    for (i = 15; i > 1; i >>= 1) if (heap[i].cost < heap[i >> 1].cost) swap2(i, i >> 1);
    for (i = 0; i < 16; i++) s = s * 3 + heap[i].cost + heap[i].cell;
    return s;
}

int main(void) {
    u8 i, j;
    u16 s;
    CHECK(cells(0) == ((8 * 3 + 9) * 3 + 10) * 3 + 11);
    CHECK(cells(1) == ((1 * 3 + 5) * 3 + 9) * 3 + 13);
    CHECK(cells(2) == ((6 * 3 + 10) * 3 + 11) * 3 + 15);
    CHECK(cells(3) == 15);
    CHECK(cells_down(0x8001) == 15); CHECK(cells_down(0x0c12) == 26);
    CHECK(cells_signed(0x8001) == 30); CHECK(cells_signed(0x0111) == 40);
    CHECK(cells_ne(0xffff) == 0x2aaa); CHECK(cells_ne(0x4004) == 0x2002);
    hits = 0; CHECK(after() == 0x1000); CHECK(hits == 66);
    hits = 0;
    CHECK(kind(3) == 0); CHECK(kind(10) == 1); CHECK(kind(19) == 1); CHECK(kind(20) == 2); CHECK(kind(255) == 2);
    CHECK(hits == 221);
    for (i = 0; i < 128; i++) high_bits(i, (u8)(i * 3 & 3));
    CHECK(oam[511] == 0); CHECK(oam[512] == 0x6c); CHECK(oam[543] == 0x6c);
    high_bits(127, 0); CHECK(oam[543] == 0x2c);
    for (i = 0; i < 16; i++) for (j = 0; j < 16; j++) map[i][j] = (u8)(i * 16 + j);
    CHECK(tile(0x35, 0xc1) == 0xc3); CHECK(tile(255, 255) == 0xff); CHECK(tile(15, 16) == 0x10);
    sx = -1; sy = -128; CHECK(tile_s() == 0x07);
    sx = 127; sy = 16; CHECK(tile_s() == 0x9f);
    for (i = 0; i < 8; i++) for (j = 0; j < 8; j++) grid[i][j] = (u8)((i * j >> 2) + 254);
    CHECK(alike() == 19);
    for (i = 0; i < 16; i++) { heap[i].cost = (u8)(200 - i * 5); heap[i].cell = i; }
    for (i = 0; i < 6; i++) { fives[i].a = 1000 * i + 7; fives[i].b = i; fives[i].c = (u8)(i + 100); fives[i].d = (u8)(i + 200); }
    for (i = 0; i < 7; i++) { threes[i].r = i; threes[i].g = (u8)(i + 50); threes[i].b = (u8)(i + 150); }
    move2(3, 9); CHECK(heap[3].cost == 155 && heap[3].cell == 9); CHECK(heap[2].cell == 2 && heap[4].cost == 180);
    move2(4, 4); CHECK(heap[4].cost == 180 && heap[4].cell == 4);
    swap2(0, 15); CHECK(heap[0].cell == 15 && heap[15].cell == 0 && heap[15].cost == 200 && heap[0].cost == 125);
    move5(1, 4); CHECK(fives[1].a == 4007 && fives[1].b == 4 && fives[1].c == 104 && fives[1].d == 204);
    CHECK(fives[0].d == 200 && fives[2].a == 2007);
    swap5(5, 0); CHECK(fives[5].a == 7 && fives[5].d == 200 && fives[0].a == 5007 && fives[0].b == 5 && fives[0].c == 105 && fives[0].d == 205);
    move3(2, 6); CHECK(threes[2].r == 6 && threes[2].g == 56 && threes[2].b == 156); CHECK(threes[1].b == 151 && threes[3].r == 3);
    rot3(); CHECK(threes[6].r == 0 && threes[6].b == 150 && threes[0].r == 1 && threes[1].g == 56 && threes[5].r == 6);
    heap[15].cost = 1; s = sift(); CHECK(heap[1].cost == 1 && heap[1].cell == 0); CHECK(s == 62017u);
    return 0;
}
