// loomcc-do: compile
// loomcc-ref-diverges: tcc [tcc-no-redef-diag] 816-tcc says nothing
// loomcc-note: F57. A constraint violation, but gcc, clang and 816-tcc go on with
// loomcc-note: the new definition, and PVSnesLib's headers define names (T_EMPTY)
// loomcc-note: that games choose too.
#define T_EMPTY 0x0000
#define T_EMPTY 5 // loomcc-warning: redefined
char value[T_EMPTY == 5 ? 1 : -1];
#define SAME(a) ((a) + 1)
#define SAME(a)   ((a)  +  1)
