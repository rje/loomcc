// loomcc-do: run
// loomcc-int: 16
// loomcc-asm-sources: parts/give-pointers.asm
// loomcc-skip-mode: ir
// In the C, `chosen`, the callbacks' arguments and what they return only have
// to do with variables, which are all in one bank. Assembly brings in
// constants from another.
#include "loomcc-test.h"
struct pair { u16 a, b; };
struct pair pairs[4];
struct pair *chosen;
static struct pair *kept;
extern const struct pair rom_pairs[2];              /* 500,501 502,503 */
void asm_choose(void);                              /* chosen = rom_pairs + 1 */
u16 asm_each(u16 (*const *table)(const struct pair *));   /* table[1](rom_pairs) */
struct pair *asm_same(struct pair *p);
static u16 low(const struct pair *p) { return p->a; }
static u16 high(const struct pair *p) { u8 i; u16 s = 0; for (i = 0; i < 3; i++) s += p->b; return s; }
static u16 (*const reads[2])(const struct pair *) = {low, high};
u16 c_add(const struct pair *p) { return p->a + p->b; }     /* called by asm_choose */
int main(void)
{
    u8 i;
    for (i = 0; i < 4; i++) { pairs[i].a = i; pairs[i].b = i * 10; }
    chosen = &pairs[2];
    CHECK(chosen->b == 20 && c_add(&pairs[3]) == 33);
    asm_choose();
    CHECK(chosen->b == 503);
    CHECK(pairs[0].a == 1005);
    kept = &pairs[1];
    CHECK(reads[pairs[1].a](kept) == 30 && reads[0](&pairs[2]) == 2);
    CHECK(asm_each(reads) == 1503);
    kept = asm_same(kept);
    CHECK(kept->b == 10 && kept == &pairs[1]);
    return 0;
}
