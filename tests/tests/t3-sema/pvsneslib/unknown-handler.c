// loomcc-do: compile
// loomcc-ref:
void nmiSet(void (*handler)(void));
extern void (*saved)(void);
void restore(void) {
  nmiSet(saved); // loomcc-warning: interrupt handler
  nmiSet(0);
}
#pragma loomcc interrupt(tick)
void tick(void) {}
void again(void) { nmiSet(saved); }
