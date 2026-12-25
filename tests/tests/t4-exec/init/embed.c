// loomcc-do: run
// loomcc-int: 16
// loomcc-ref:
// C23's #embed: a file as the elements of an array.
#include "loomcc-test.h"
#define FILE_NAME "six.bin"
#define SOME 2
static const u8 all[] = {
#embed "six.bin"
};
static const u8 part[] = {
#embed FILE_NAME limit(SOME + 1) prefix(1, ) suffix(, 9)
};
static const u16 words[] = {
#embed "six.bin" loomcc::words gnu::offset(2)
};
static const u8 none[] = {
#embed "six.bin" limit(0) if_empty(7, 8) prefix(1, )
};
struct tile { u8 n; u8 bits[6]; } tile = { 6, {
#embed "six.bin"
} };
#ifndef __has_embed
#error "__has_embed is defined"
#endif
#if __has_embed("six.bin") != __STDC_EMBED_FOUND__ || __has_embed("six.bin" limit(0)) != __STDC_EMBED_EMPTY__ || __has_embed("no.bin") || !defined(__has_include)
#error "what __has_embed is"
#endif
int main(void) {
  CHECK(sizeof all == 6 && all[0] == 65 && all[1] == 66 && all[2] == 0 && all[3] == 255 && all[5] == 0x12);
  CHECK(sizeof part == 5 && part[0] == 1 && part[1] == 65 && part[3] == 0 && part[4] == 9);
  CHECK(sizeof words == 4 && words[0] == 0xff00u && words[1] == 0x1234);
  CHECK(sizeof none == 2 && none[1] == 8);
  CHECK(tile.bits[3] == 255 && tile.bits[4] == 0x34);
  return 0;
}
