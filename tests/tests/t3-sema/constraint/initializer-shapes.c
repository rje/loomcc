// loomcc-do: syntax
#include <stddef.h>
struct s { int a; int b : 3; };
struct s x = 3; // loomcc-error
int back[3] = { [-1] = 1 }; // loomcc-error: negative
int n;
int moving[3] = { [n] = 1 }; // loomcc-error: constant
unsigned at = offsetof(struct s, b); // loomcc-error: bit-field
void *mixed = L"a" u"b"; // loomcc-error
void f(void) { struct s y = 1; } // loomcc-error
int g(void) { return _Generic(1, default: 1, default: 2); } // loomcc-error
int h(void) { return _Generic(1, int: 1, signed: 2); } // loomcc-error: compatible
struct t { struct s in; int z; } ok = { 1, 2, 3 }, ok2 = { .in = { 1 }, 4 };
void k(struct s v) { struct s w = v; struct t u = { v, 1 }; }
