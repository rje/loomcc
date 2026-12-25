// loomcc-do: syntax
// loomcc-no-warnings
// Types completed later, or never needed complete.
struct s;
struct s later;
extern struct s *table[3];
struct s get(void);
void take(struct s x);
struct s { int a; struct s *next; };
extern struct s rows[];
int at(int cells[static 3], int fixed[const 2], struct s line[]) { return cells[0] + fixed[1] + line[2].a + rows[1].a; }
int f(void) { return get().a + later.a; }
