// loomcc-do: compile
// loomcc-ref:
// What inline assembly cannot do is refused, never dropped.
int renamed(void) __asm__("other"); // loomcc-error
int f(int n) {
  int here;
  __asm__("lda here"); // loomcc-error
  __asm__("lda table,x\n sta n"); // loomcc-error
  __asm__("inc %0" : "=r"(here)); // loomcc-error
  __asm__(); // loomcc-error
  __asm__(L"nop"); // loomcc-error
  return 1;
}
