// loomcc-do: syntax
// loomcc-note: C17 wants a statement after a label; C23 does not.
void f(void) { { goto end; end: } }
void g(void) { x: }
void h(int n) { switch (n) { case 1: g(); default: } }
