// loomcc-do: compile
// loomcc-ref:
// loomcc-error@*: initialised variables
// F39: initial values are copied to RAM from one bank.
int big[20000] = {1};
int f(int i) { return big[i]++; }
