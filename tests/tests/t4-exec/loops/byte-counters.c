// loomcc-do: run
// loomcc-int: agnostic
// Byte counters kept in 16-bit registers: every way they can wrap.
typedef unsigned char u8;
typedef signed char s8;
typedef unsigned short u16;
extern void abort(void);

u8 a[256], b[256];
u16 w[256];
volatile u8 vlimit;

static u16 hash;
static void mix(u16 v) { hash = (u16)((hash << 1 | hash >> 15) ^ v); }

void setup(void) { u8 i = 0; do { a[i] = (u8)(i * 7 + 3); b[i] = 0; w[i] = i; } while (++i); }
u8 count_wrap(void) { u8 i, n = 0; for (i = 250; i >= 5; i++) { n++; a[i]++; } return n; }
u8 down_to_zero(void) { u8 i, n = 0; for (i = 200; i != 0; i--) n += a[i]; return n; }
u8 down_wraps(void) { u8 i = 3, n = 0; while (i-- != 0) n += a[i]; mix(a[i]); mix(i); return n; }
u8 big_steps(void) { u8 i, k = 0; for (i = 10; i != 10 + 56; i += 200) { k ^= a[i]; if (++k == 0) break; } return k; }
u8 sub_steps(void) { u8 i, k = 0; for (i = 255; i > 9; i -= 10) k += a[i]; mix(i); return k; }
u8 half_steps(void) { u8 i = 5, k, s = 0; for (k = 0; k < 4; k++) { i -= 128; s += a[i]; mix(w[i]); } return s; }
u16 limit(u8 n) { u8 i; u16 s = 0; for (i = 0; i < n; i++) s += w[i]; return s; }
u16 limit_eq(u8 n) { u8 i; u16 s = 0; for (i = 0; i <= n; i++) { s += w[i]; if (s > 30000) break; } return s; }
u16 from(u8 i) { u16 s = 0; for (; i; i++) s += w[i]; return s; }
u16 from_step(u8 i, u8 step) { u16 s = 0; u8 n; for (n = 0; n < 40; n++) { s += w[i]; i += 3; b[i] = step; } return s ^ i; }
u16 twice_a_round(void) { u8 i, k = 0; u16 s = 0; for (i = 0; k < 90; k++) { i += 2; s += w[i]; i += 5; s ^= w[i]; } return s; }
u16 changing_limit(void) { u8 i, n = 100; u16 s = 0; for (i = 0; i < n; i++) { s += w[i]; n--; } mix(i); mix(n); return s; }
u16 reads_volatile(void) { u8 i; u16 s = 0; vlimit = 17; for (i = 0; i < vlimit; i++) s += w[i]; return s; }
u16 reset(void) { u8 i, k; u16 s = 0; i = 0; for (k = 0; k < 200; k++) { s += w[i]; if (++i == 24) i = 0; } return s + i; }
u16 set_by_load(void) { u8 i = 1, k; u16 s = 0; for (k = 0; k < 50; k++) { i = a[i]; s += w[i]; i++; s ^= w[i]; } return s; }
u16 signed_counter(void) { s8 i; u16 s = 0; for (i = -20; i < 20; i++) { s += (u16)(i * 3); s ^= w[(u8)i]; } return s; }
u16 after(void) { u8 i; for (i = 0; i < 255; i++) if (a[i] == 0x99 && w[i] > 200) break; mix(a[i]); mix(w[i]); return i + 1; }
u16 nested(void) { u8 y, x; u16 s = 0; for (y = 0; y < 16; y++) for (x = 0; x < 16; x++) s += w[(u8)(y * 16 + x)] ^ y; return s; }
u8 sums(u8 x, u8 y) { u8 r = x + y; r = r - (u8)(x & y); r |= x ^ 0x5a; r = (u8)(r + 1); return r & y; }
u8 order(u8 x) { u16 z = 0; u8 d = 0, k; for (k = 0; k < 9; k++) { u16 t = z + k; z = x; x += 31; d = (u8)t; mix(d); } return d; }

int main(void)
{
  setup();
  mix(count_wrap()); mix(down_to_zero()); mix(down_wraps()); mix(big_steps()); mix(sub_steps()); mix(half_steps());
  mix(limit(0)); mix(limit(1)); mix(limit(255)); mix(limit_eq(0)); mix(limit_eq(254)); mix(limit_eq(255));
  mix(from(0)); mix(from(255)); mix(from(77)); mix(from_step(200, 9)); mix(twice_a_round());
  mix(changing_limit()); mix(reads_volatile()); mix(reset()); mix(set_by_load()); mix(signed_counter());
  mix(after()); mix(nested()); mix(sums(200, 100)); mix(sums(3, 250)); mix(order(240));
  { u8 i = 0; do { mix(a[i]); mix(b[i]); } while (++i); }
  if (hash != 16222u) abort();
  return 0;
}
