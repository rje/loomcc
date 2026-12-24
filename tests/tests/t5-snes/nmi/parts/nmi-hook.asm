.include "hdr.asm"
.SECTION ".hook" SUPERFREE
hook:
  jsl from_asm
  rtl
.ENDS
