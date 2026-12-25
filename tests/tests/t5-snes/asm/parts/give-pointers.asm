.include "hdr.asm"
.accu 16
.index 16
.16bit

.SECTION "rom_pairs" SUPERFREE
rom_pairs: .dw 500, 501, 502, 503
.ENDS

; void asm_choose(void): chosen = &rom_pairs[1]; pairs[0].a = c_add(chosen)
.SECTION "asm_choose" SUPERFREE
asm_choose:
  rep #$30
  lda.w #:rom_pairs
  sta.l chosen + 2
  pha
  lda.w #rom_pairs + 4
  sta.l chosen
  pha
  jsl c_add
  pla
  pla
  lda.b tcc__r0
  sta.l pairs
  rtl
.ENDS

; u16 asm_each(table): table[1](rom_pairs), the table's address at 4,s.
.SECTION "asm_each" SUPERFREE
asm_each:
  rep #$30
  lda 4,s
  sta.b tcc__r9
  lda 6,s
  sta.b tcc__r9h
  ldy.w #4
  lda [tcc__r9],y
  tax
  ldy.w #6
  lda [tcc__r9],y
  stx.b tcc__r10
  sta.b tcc__r10h
  lda.w #:rom_pairs
  pha
  lda.w #rom_pairs
  pha
  jsl asm_each_call
  pla
  pla
  rtl
asm_each_call:
  jml [tcc__r10]
.ENDS

; struct pair *asm_same(p): in tcc__r0 and tcc__r0h.
.SECTION "asm_same" SUPERFREE
asm_same:
  rep #$30
  lda 4,s
  sta.b tcc__r0
  lda 6,s
  sta.b tcc__r0h
  rtl
.ENDS
