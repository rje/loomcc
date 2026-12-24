// loomcc-do: run
// loomcc-int: agnostic
// loomcc-ref: host, host16
// loomcc-note: F20: bytes that are not UTF-8 (this file is Latin-1), and wide strings.
#include "loomcc-test.h"
// Comment: café
static const char menu[] = "café \xe9";
static const unsigned short wide[] = u"\x1234\u00e9\U0001f600" u"z";
int main(void) {
  CHECK(sizeof menu == 7);
  CHECK((u8)menu[3] == 0xe9 && (u8)menu[5] == 0xe9 && menu[3] == 'é');
  CHECK(sizeof wide / sizeof wide[0] == 6);
  CHECK(wide[0] == 0x1234 && wide[1] == 0xe9 && wide[2] == 0xd83d && wide[3] == 0xde00 && wide[4] == 'z' && wide[5] == 0);
  CHECK(L'\u00e9' == 0xe9);
  return 0;
}
