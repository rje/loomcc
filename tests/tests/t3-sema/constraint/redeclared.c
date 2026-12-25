// loomcc-do: syntax
// One name, one declaration in a scope (C17 6.7p3).
typedef int T;
int T; // loomcc-error: different kind
typedef int U;
typedef char U; // loomcc-error: typedef redefinition
extern int sized[3];
extern int sized[4]; // loomcc-error: conflicting types
int proto(int a, int a); // loomcc-error: (redefinition of parameter|parameter)
int params(int a, char a) { return 0; } // loomcc-error: (redefinition of parameter|parameter)
void f(int p)
{
  int p; // loomcc-error: (redefinition|redeclared)
  int x;
  char x; // loomcc-error: (redefinition|conflicting|redeclaration)
  static int x; // loomcc-error: (redefinition|redeclaration|static declaration)
  enum { x }; // loomcc-error: (redefinition|redeclared)
}
struct s { int a; struct { char a; }; }; // loomcc-error: (duplicate member|redeclares)
