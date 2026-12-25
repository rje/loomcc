// loomcc-do: run
// loomcc-int: 16
// loomcc-ref: host16
// Pointers kept in structures, with something added to them; pointers that may
// be null or not.
#include "loomcc-test.h"
typedef struct node { const u8 *cells; u16 *words; struct node *next; struct node *others; u8 width; u16 stride; } node;
static const u8 low[24] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23};
u16 words[32];
node nodes[4];
const u8 *seen;
u16 *place;

u8 cell(const node *n, u8 x, u8 y) { return n->cells[(u16)(y * n->width) + x]; }
const u8 *cell_at(const node *n, u16 i) { return n->cells + i; }
u16 *word_at(const node *n, u8 y) { return &n->words[(u16)(y * n->stride)]; }
const u8 *fixed(const node *n) { return n->cells + 5; }
u16 next_word(const node *n, u8 i) { return n->next->words[i]; }
node *other(node *n, u8 i) { return &n->others[i]; }
node *step(node *n) { n = &n->others[1]; n = &n->others[1]; return n; }
u8 chain(const node *n) { u8 c = 0; while (n != 0) { c++; n = n->next; } return c; }
u8 ends(const node *n) { return n->next == 0; }
u8 same(const node *a, const node *b) { return a->next == b; }
void keep(const node *n, u8 i) { seen = &n->cells[i & 7]; place = &n->words[i ^ 1]; }
u16 many(const node *n, u8 a, u8 b, u8 c, u8 d) {
  u16 s = 0;
  u8 i, j;
  for (i = a; i < b; i++)
    for (j = c; j < d; j++) {
      const u8 *p = &n->cells[(u16)(i * n->width)];
      u16 *q = &n->words[(u16)(j * n->stride)];
      s += p[j] * 3 + *q;
      *q = s + i;
    }
  return s;
}
int main(void) {
  u8 i;
  for (i = 0; i < 32; i++) words[i] = i * 257;
  for (i = 0; i < 4; i++) {
    nodes[i].cells = low + i; nodes[i].words = words + i; nodes[i].next = i < 3 ? &nodes[i + 1] : 0;
    nodes[i].others = nodes; nodes[i].width = 4 + i; nodes[i].stride = 3;
  }
  CHECK(cell(nodes, 3, 2) == 11 && cell(nodes + 2, 1, 3) == 21);
  CHECK(cell_at(nodes + 1, 7) == low + 8 && *cell_at(nodes + 1, 7) == 8);
  CHECK(word_at(nodes + 3, 4) == words + 15 && *word_at(nodes + 3, 4) == 15 * 257);
  CHECK(fixed(nodes + 2) == low + 7);
  CHECK(next_word(nodes, 9) == 2570);
  CHECK(other(nodes, 3) == nodes + 3 && step(nodes + 3) == nodes + 1);
  CHECK(chain(nodes) == 4 && chain(nodes + 3) == 1 && chain(0) == 0);
  CHECK(!ends(nodes) && ends(nodes + 3));
  CHECK(same(nodes, nodes + 1) && !same(nodes, nodes + 2) && same(nodes + 3, 0));
  keep(nodes + 1, 14); CHECK(seen == low + 7 && place == words + 16);
  CHECK(many(nodes, 1, 3, 0, 4) == 12670);
  CHECK(words[0] == 4731 && words[3] == 5557 && words[6] == 7946 && words[9] == 12672);
  return 0;
}
