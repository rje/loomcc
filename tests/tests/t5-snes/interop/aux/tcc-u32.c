typedef unsigned char u8;
typedef unsigned long long u32;
typedef signed long long s32;
struct R { u8 a; u32 score; u8 b; s32 delta; };
extern struct R shared;
unsigned tcc_size(void) { return sizeof(struct R); }
u32 tcc_add(u32 x, u8 k, u32 y) { return x + y + k; }
void tcc_fill(struct R *r) { r->a = 1; r->score = 123456; r->b = 2; r->delta = -70000; }
u32 unit_mix(u32 x, s32 y);
u8 tcc_calls_unit(void) { return unit_mix(100000, -5) == 299985; }
