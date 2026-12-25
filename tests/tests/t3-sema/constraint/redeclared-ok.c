// loomcc-do: syntax
// loomcc-no-warnings
// Names that may be declared again.
typedef unsigned char u8;
typedef unsigned char u8;
extern int grows[];
extern int grows[4];
int grows[4];
int twice;
int twice;
int fn(int a, int b);
int fn(int, int);
typedef void nothing;
int none(nothing);
static int hidden(void);
static int hidden(void) { return twice; }
int fn(int a, int b)
{
  int x = a;
  extern int twice;
  extern int twice;
  { int x = b; int a = x; twice += a; }
  for (int x = 0; x < 3; x++) { int x = 2; twice += x; }
  { typedef int u8; u8 y = 300; twice += y; }
  return x + hidden();
}
struct s { int a; struct { int b; union { int c; char d; }; }; struct { int a; } e; };
