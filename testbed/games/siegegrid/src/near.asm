.include "hdr.asm"

.accu 16
.index 16
.16bit

.section ".near_text" superfree

; u16 cells_apart(u8 a, u8 b): steps between two cells, y in the high four bits
cells_apart:
    php
    sep #$20
    lda 5,s
    and #$0f
    sta.b tcc__r1
    lda 6,s
    and #$0f
    sec
    sbc.b tcc__r1
    bpl +
    eor #$ff
    inc a
+   sta.b tcc__r1
    lda 5,s
    lsr a
    lsr a
    lsr a
    lsr a
    sta.b tcc__r2
    lda 6,s
    lsr a
    lsr a
    lsr a
    lsr a
    sec
    sbc.b tcc__r2
    bpl +
    eor #$ff
    inc a
+   clc
    adc.b tcc__r1
    rep #$20
    and #$00ff
    sta.b tcc__r0
    plp
    rtl

; void all_units(void): unit_tick(i), a function in C, for each unit
all_units:
    php
    rep #$30
    ldx #0
-   phx
    sep #$20
    txa
    pha
    rep #$20
    jsl unit_tick
    sep #$20
    pla
    rep #$20
    plx
    inx
    cpx #12
    bne -
    plp
    rtl

.ends
