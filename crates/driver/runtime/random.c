/* PVSnesLib's rand: a shift register of 16 bits. The new bit is the sum of the
 * bits 0, 2, 3 and 5. */
typedef unsigned short u16;

extern u16 snes_rand_seed;

u16 rand(void)
{
    u16 s = snes_rand_seed;
    u16 t = s >> 2 ^ s;

    t = (t >> 1 ^ s) >> 2 ^ s;
    return snes_rand_seed = s >> 1 | t << 15;
}
