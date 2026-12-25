; loomcc's own start-up code and vertical blanking interrupt.
; ENTRY, FIRST and FAST are filled in by loomcc (crates/driver/src/rom.rs).
.include "hdr.asm"
.accu 16
.index 16
.16bit

; What compiled code keeps in direct page, $00-$2F: its own, and one more for
; interrupts.
.RAMSECTION "lcc.direct" BANK 0 SLOT 1 ORGA 0 FORCE
lcc_direct dsb 0
; (Hand-written assembly knows them by 816-tcc's names.)
tcc__r0 dsb 2
tcc__r0h dsb 2
tcc__r1 dsb 2
tcc__r1h dsb 2
tcc__r2 dsb 2
tcc__r2h dsb 2
tcc__r3 dsb 2
tcc__r3h dsb 2
tcc__r4 dsb 2
tcc__r4h dsb 2
tcc__r5 dsb 2
tcc__r5h dsb 2
tcc__r9 dsb 2
tcc__r9h dsb 2
tcc__r10 dsb 2
tcc__r10h dsb 2
lcc_direct_rest dsb 16
.ENDS
.RAMSECTION "lcc.direct.interrupt" BANK 0 SLOT 1 ALIGN 256 KEEP
lcc_direct_interrupt dsb 48
.ENDS
.RAMSECTION "lcc.interrupt" BANK $7E SLOT 2 KEEP
lcc_handler dsb 4
lcc_line_handler dsb 4
lcc_in_interrupt dsb 2
; The text screen (console.c): where it is here and in video memory, and which
; rows changed.
lcc_text dsb 2
lcc_text_map dsb 2
lcc_text_rows dsb 2
; What plays the music (sound.c), and what reads the mice (snesio.c).
lcc_music dsb 4
lcc_mice dsb 4
.ENDS

; Variables with an initial value: here, copied from "glob.data".
.RAMSECTION "globram.data" BANK $7F SLOT 3 KEEP
.ENDS
.SECTION "glob.data" SUPERFREE KEEP
lcc_initial:
.ENDS

; The CPU takes its vectors from bank 0.
.BASE $00
.BANK 0
.ORG 0
{FIRST}
.SECTION "lcc.vectors" FORCE
tcc__start:
  sei
  clc
  xce
  jml lcc_start
VBlank:
  jml lcc_vblank
LineHandler:
  jml lcc_line
EmptyHandler:
  rti
.ENDS

.BASE {BASE}
.SECTION "lcc.start" SUPERFREE
lcc_zero:
  .db 0
lcc_hidden:
  .db $f0
; Registers that do not start at 0, and their values (mode 7's take two bytes).
lcc_registers:
  .db $00,$8f, $15,$80, $1b,$00, $1b,$01, $1e,$00, $1e,$01, $30,$30, $32,$e0
lcc_registers_end:

lcc_start:
  rep #$38
  ldx.w #$1fff
  txs
  lda.w #$0
  tcd
  pha
  plb
  plb
  ; The registers are in bank 0.
  sep #$20
  lda.b #$8f
  sta.w $2100
  stz.w $4200
  stz.w $420b
  stz.w $420c
  lda.b #{FAST}
  sta.w $420d
  lda.b #$ff
  sta.w $4201
  ; Twice, for those that take two bytes.
  ldx.w #$32
-:
  stz.w $2101,x
  stz.w $2101,x
  dex
  bpl -
  rep #$20
  lda.w #$0
  tay
  tax
-:
  lda.l lcc_registers,x
  tay
  and.w #$ff
  sta.b $00
  tya
  xba
  sep #$20
  ldy.b $00
  sta.w $2100,y
  rep #$20
  inx
  inx
  cpx.w #lcc_registers_end-lcc_registers
  bne -

  ; All of RAM is 0: two times 64 KB from the byte at lcc_zero.
  stz.w $2181
  stz.w $2182
  lda.w #$8008
  sta.w $4300
  lda.w #lcc_zero
  sta.w $4302
  ldx.w #:lcc_zero
  stx.w $4304
  stz.w $4305
  sep #$20
  lda.b #$1
  sta.w $420b
  sta.w $420b
  ; Video memory too,
  stz.w $2116
  stz.w $2117
  ldx.w #$1809
  stx.w $4300
  sta.w $420b
  ; colours,
  stz.w $2121
  ldx.w #$2208
  stx.w $4300
  ldx.w #$200
  stx.w $4305
  sta.w $420b
  ; and the objects, out of sight.
  ldx.w #$0
  stx.w $2102
  ldx.w #$0408
  stx.w $4300
  ldx.w #lcc_hidden
  stx.w $4302
  ldx.w #$200
  stx.w $4305
  sta.w $420b
  ldx.w #lcc_zero
  stx.w $4302
  ldx.w #$20
  stx.w $4305
  sta.w $420b

  ; Initial values.
  ldx.w #SECTIONEND_globram.data-SECTIONSTART_globram.data
  beq +
  stx.w $4305
  ldx.w #$0
  stx.w $2181
  lda.b #$1
  sta.w $2183
  ldx.w #$8000
  stx.w $4300
  ldx.w #lcc_initial
  stx.w $4302
  lda.b #:lcc_initial
  sta.w $4304
  lda.b #$1
  sta.w $420b
+:
  ; Variables are in bank $7E.
  lda.b #$7e
  pha
  plb
  ; Interrupts at vertical blanking, and the joypads read.
  lda.l $004210
  lda.b #$81
  sta.l $004200
  rep #$30
  cli
  jsl {ENTRY}
exit:
abort:
lcc_stop:
  wai
  bra lcc_stop
.ENDS

.SECTION "lcc.vblank" SUPERFREE
lcc_vblank:
  rep #$38
  pha
  phx
  phy
  phd
  phb
  sep #$20
  lda.b #$7e
  pha
  plb
  lda.l $004210
  rep #$20
  inc.w snes_frames
  ; Still at work on the last one?
  lda.w lcc_in_interrupt
  bne lcc_vblank_end
  inc.w lcc_in_interrupt
  lda.w #lcc_direct_interrupt
  tcd
  lda.w lcc_text_rows
  beq +
  jsl lcc_show_text
+:
  lda.w lcc_handler
  ora.w lcc_handler+2
  beq +
  jsl lcc_call_handler
  rep #$30
+:
  jsl lcc_read_pads
  stz.w lcc_in_interrupt
lcc_vblank_end:
  rep #$30
  plb
  pld
  ply
  plx
  pla
  rti

lcc_call_handler:
  sep #$20
  lda.w lcc_handler+2
  pha
  rep #$20
  lda.w lcc_handler
  dec a
  pha
  rtl

; The beam is at the line of snes_on_line. This cannot come while the one above
; is at work: an interrupt masks this kind. The other way round, it finds
; lcc_in_interrupt.
lcc_line:
  rep #$38
  pha
  phx
  phy
  phd
  phb
  sep #$20
  lda.b #$7e
  pha
  plb
  lda.l $004211
  rep #$20
  inc.w lcc_in_interrupt
  lda.w #lcc_direct_interrupt
  tcd
  lda.w lcc_line_handler
  ora.w lcc_line_handler+2
  beq +
  jsl lcc_call_line_handler
  rep #$30
+:
  dec.w lcc_in_interrupt
  plb
  pld
  ply
  plx
  pla
  rti

lcc_call_line_handler:
  sep #$20
  lda.w lcc_line_handler+2
  pha
  rep #$20
  lda.w lcc_line_handler
  dec a
  pha
  rtl

; 28 rows of 32 characters to $0400 of video memory, with channel 7.
lcc_show_text:
  ; A: the first row, and + 256 * the one after the last; 32 words each.
  stz.w lcc_text_rows
  sta.b $00
  and.w #$ff
  sta.b $02
  xba
  lsr a
  lsr a
  lsr a
  sta.b $04
  clc
  adc.w lcc_text_map
  sta.l $002116
  lda.b $04
  asl a
  clc
  adc.w lcc_text
  sta.l $004372
  lda.b $00
  xba
  and.w #$ff
  sec
  sbc.b $02
  xba
  lsr a
  lsr a
  sta.l $004375
  lda.w #$1801
  sta.l $004370
  sep #$20
  lda.b #$80
  sta.l $002115
  lda.b #$7e
  sta.l $004374
  lda.b #$80
  sta.l $00420b
  rep #$20
  rtl

lcc_read_pads:
  ; The console reads them in the first three lines.
  sep #$20
-:
  lda.l $004212
  lsr a
  bcs -
  rep #$20
  ldx.w #$2
-:
  lda.l $004218,x
  ; A mouse or nothing is no joypad.
  bit.w #$f
  beq +
  lda.w #$0
+:
  tay
  eor.w snes_pad,x
  sta.b $00
  tya
  sta.w snes_pad,x
  and.b $00
  ora.w snes_pressed_next,x
  sta.w snes_pressed_next,x
  dex
  dex
  bpl -
  lda.w lcc_mice
  ora.w lcc_mice+2
  beq +
  jsl lcc_call_mice
  rep #$30
+:
  rtl

lcc_call_mice:
  sep #$20
  lda.w lcc_mice+2
  pha
  rep #$20
  lda.w lcc_mice
  dec a
  pha
  rtl
.ENDS

; void nmiSet(void (*handler)(void)): two words on the stack.
.SECTION "lcc.nmiSet" SUPERFREE
nmiSet:
  ; No interrupt calls a half-written address.
  inc.w lcc_in_interrupt
  lda.b 4,s
  sta.w lcc_handler
  lda.b 6,s
  sta.w lcc_handler+2
  dec.w lcc_in_interrupt
  rtl
.ENDS

; void snes_wait(void)
.SECTION "lcc.wait" SUPERFREE
snes_wait:
  ; Music first: vertical blanking is for the program.
  lda.w lcc_music
  ora.w lcc_music+2
  beq +
  jsl lcc_call_music
  rep #$30
+:
  lda.w snes_frames
-:
  wai
  cmp.w snes_frames
  beq -
  ; What was pressed since the last time.
  lda.w snes_pressed_next
  sta.w snes_pressed
  lda.w snes_pressed_next+2
  sta.w snes_pressed+2
  stz.w snes_pressed_next
  stz.w snes_pressed_next+2
  rtl
lcc_call_music:
  sep #$20
  lda.w lcc_music+2
  pha
  rep #$20
  lda.w lcc_music
  dec a
  pha
  rtl
.ENDS

; void *lcc_heap(void): the memory after the variables in bank $7F.
.SECTION "lcc.heap" SUPERFREE
lcc_heap:
  lda.w #SECTIONEND_globram.data
  sta.b $00
  lda.w #$7f
  sta.b $02
  rtl
.ENDS
