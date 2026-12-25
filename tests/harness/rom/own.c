/* loomcc-tests ROM harness for `loomcc --standalone` (mode `own`): it is
 * compiled with the test, whose main, abort and exit have other names (see
 * harness.asm for what the runner reads). What the test prints with loomcc's own
 * stdio is kept here, and compared by the runner. */

int loomcc_test_main();

volatile unsigned short test_done, test_status;
volatile int test_result;
char loomcc_out_buf[4096];
unsigned short loomcc_out_len;

int putchar(int c) {
  if (loomcc_out_len < sizeof loomcc_out_buf) loomcc_out_buf[loomcc_out_len] = (char)c;
  loomcc_out_len++;
  return c & 0xff;
}

static void finish(unsigned short status, int result) {
  test_status = status;
  test_result = result;
  test_done = 1;
  for (;;) ;
}

void loomcc_test_abort(void) { finish(0xdead, 0); }
void loomcc_test_exit(int status) { finish(0xe817, status); }
void loomcc_test_fail_line(int line) { finish(0xc4ec, line); }

/* (Through a pointer, so that the test's main stays a function.) */
static int (*volatile test)() = loomcc_test_main;
void loomcc_own_harness(void) { finish(0x600d, test()); }
