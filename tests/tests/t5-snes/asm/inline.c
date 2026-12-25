// loomcc-do: run
// loomcc-int: 16
// loomcc-ref:
// loomcc-skip-mode: ir
// Assembly between the C: it may change every register, width and variable, reaches private
// variables, functions and enumeration constants by their C names, and may call C back.
#include "loomcc-test.h"
enum { STEP = 3, x = 9 };
u16 shared = 5;
static u16 counter;
static const u16 table[3] = {100, 200, 300};
static u8 bytes[4];
static u16 *where = &counter;
static u16 twice(u16 a) { counter++; return (u16)(a * 2); }
static u16 bump(u16 by) {
  static u16 calls;
  asm("  lda calls     ; calls, not counter\n"
      "  clc\n"
      "  adc.w #STEP\n"
      "  sta calls\n"
      "  ldx #2\n"
      "  lda.l table,x\n"
      "  sta bytes\n"
      "  sep #$30\n"
      "  lda #$55\n"
      "  sta.w bytes+3\n"
      "  ldx #0\n"
      "  ldy #0");
  return (u16)(calls + by);
}
static u16 result;
static u16 through(u16 v) {
  static u16 arg;
  arg = v;
  __asm__ volatile("lda arg\n pha\n jsl twice\n pla\n lda.b tcc__r0\n sta result" : : : "memory", "a");
  return result;
}
static inline void flag(void) { asm("lda.l shared\n eor #$ffff\n sta.l shared"); }
int main(void) {
  u16 i, sum = 0;
  *where = 7;
  for (i = 0; i < 4; i++) sum = (u16)(sum + bump(i));
  CHECK(sum == 3 + 6 + 9 + 12 + 6);
  CHECK(bytes[0] == 200 && bytes[1] == 0 && bytes[3] == 0x55);
  for (i = 1; i < 4; i++) CHECK(through((u16)(i * 10)) == i * 20);
  CHECK(counter == 10 && *where == 10);
  flag();
  CHECK(shared == 0xfffa);
  flag();
  CHECK(shared == 5);
  asm("lda.w from_below\n jsl elsewhere");
  CHECK(result == 77);
  return 0;
}
asm(".SECTION \"elsewhere\" SUPERFREE\nelsewhere:\n  lda #77\n  sta result\n  rtl\n.ENDS\n.RAMSECTION \"below\" BANK $7E SLOT 2\nfrom_below dw\n.ENDS");
