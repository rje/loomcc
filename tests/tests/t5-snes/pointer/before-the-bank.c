// loomcc-do: run
// loomcc-int: 16
// loomcc-ref-diverges: tcc-rom 816-tcc's pointer arithmetic carries into the next bank
// `p - 2` of a pointer to the start of a bank is no address, but `p - 2 + n`
// is one again. (PVSnesLib's malloc_init does this with a heap at $7F0000.)
#include "loomcc-test.h"
#define NEVER __attribute__((noinline)) static
static u8 memory[0x100];
NEVER void last_word(void *heap, u16 length) { *(u16 *)((char *)heap + length - 2) = 0x1234; }
NEVER u16 word_at(u16 *p, u16 n) { return (p - 40 + n)[0]; }
NEVER u8 byte_at(u8 *p, u16 n) { return (p - 0x90 + n)[0]; }
NEVER u8 far_before(u16 n) { return (memory - 0x9000 + n)[0]; }
NEVER u8 index_far_before(u16 n) { return memory[n - 0x9000]; }
NEVER u8 parameter(u8 *near, u16 n) { near[1]++; return (near - 0x9000 + n)[0]; }
NEVER u8 scaled(u8 *p, u16 n, u8 v) { (p - 6 + n * 3)[0] = v; return (p - 6 + n * 3)[0]; }
int main(void) {
  u8 *start = (u8 *)0x7f0000L;
  for (u16 k = 0; k < sizeof memory; k++) memory[k] = (u8)k;
  last_word(start, 0x9040);
  start[0x9040] = 0x56;
  CHECK(start[0x903e] == 0x34 && start[0x903f] == 0x12);
  CHECK(word_at((u16 *)start, 0x481f + 40) == 0x1234);
  CHECK(byte_at(start, 0x90d0) == 0x56);
  CHECK(far_before(0x9005) == 5);
  CHECK(index_far_before(0x9006) == 6);
  CHECK(parameter(memory, 0x9001) == 2);
  CHECK(scaled(start, 0x3002, 77) == 77 && start[0x9000] == 77);
  return 0;
}
