// loomcc-do: syntax
struct s;
extern struct s rows[3]; // loomcc-error: incomplete
extern int grid[3][]; // loomcc-error: incomplete
struct s never; // loomcc-error: (incomplete|never completed)
struct s get(void);
void take(struct s x) { } // loomcc-error: incomplete
void f(void) { get(); } // loomcc-error: incomplete
struct s make(void) { } // loomcc-error: incomplete
enum { }; // loomcc-error
int two(void, int); // loomcc-error: void
int count[static 3]; // loomcc-error: static
int fixed[const 3]; // loomcc-error: qualifier
