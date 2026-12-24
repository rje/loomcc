// loomcc-do: compile
// loomcc-ref:
// Inline assembly is refused, never dropped (816-tcc refuses it too).
asm("nop"); // loomcc-error
int renamed(void) __asm__("other"); // loomcc-error
int f(void) {
  __asm__ volatile("wai"); // loomcc-error
  return 1;
}
