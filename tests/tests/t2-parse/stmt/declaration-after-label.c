// loomcc-do: syntax
// loomcc-note: C17 wants a statement after a label; C23 also takes a declaration.
void f(void) { goto l; l: int x = 1; (void)x; }
int g(int n) { switch (n) { case 1: int y = n; return y; default: struct s { int m; } z = {n}; return z.m; } }
