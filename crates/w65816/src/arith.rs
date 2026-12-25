//! Multiplication and division routines on the CPU's multiplier (8x8 bits,
//! done 8 cycles after the write to $4203) and divider (16/8 bits, 16 cycles
//! after the write to $4206). The instructions between that write and the one
//! that reads take at least so long by themselves, as in PVSnesLib's library;
//! `loomcc-emu` reports a program that reads earlier.
//!
//! Interrupts do not save those registers, so interrupt code gets versions
//! that do without: only main-line code may use the ones here.
//!
//! `@` stands for the routine's name, `~` for four bytes in bank $7E.

/// $18/$1a * $1c/$1e, low 32 bits, to A (low) and X (high).
///
/// With a = a1:a0 (words): a0*b0 in full, and the low words of a0*b1 and a1*b0
/// on top. A high word is mostly 0 or, for a small negative number, -1.
pub(crate) fn mul32(name: &str) -> String {
    let mut s = String::from(
        "@:
  sep #$20
  lda.b $18
  sta.l $004202
  lda.b $1c
  sta.l $004203
  rep #$20
  nop
  nop
  nop
  lda.l $004216
  sta.w ~
  sep #$20
  lda.b $1d
  sta.l $004203
  rep #$20
  nop
  nop
  nop
  lda.l $004216
  tax
  sep #$20
  lda.b $19
  sta.l $004202
  lda.b $1c
  sta.l $004203
  rep #$20
  nop
  txa
  clc
  adc.l $004216
  tax
  lda.w #$0000
  ror a
  xba
  asl a
  sta.w ~+2
  sep #$20
  lda.b $1d
  sta.l $004203
  rep #$20
  txa
  xba
  and.w #$00ff
  clc
  adc.w ~+2
  adc.l $004216
  sta.w ~+2
  txa
  xba
  and.w #$ff00
  clc
  adc.w ~
  sta.w ~
  bcc @_low
  inc.w ~+2
@_low:
",
    );
    for (low, high, part) in [(0x18, 0x1e, "a"), (0x1c, 0x1a, "b")] {
        // ~+2 += low word of (word at `low`) * (word at `high`).
        s += &format!(
            "  lda.b ${high:x}
  beq @_{part}
  inc a
  bne @_{part}1
  lda.w ~+2
  sec
  sbc.b ${low:x}
  sta.w ~+2
  bra @_{part}
@_{part}1:
  sep #$20
  lda.b ${low:x}
  sta.l $004202
  lda.b ${high:x}
  sta.l $004203
  rep #$20
  nop
  lda.w ~+2
  clc
  adc.l $004216
  sta.w ~+2
  sep #$20
  lda.b ${high1:x}
  sta.l $004203
  nop
  nop
  lda.w ~+3
  clc
  adc.l $004216
  sta.w ~+3
  lda.b ${low1:x}
  sta.l $004202
  lda.b ${high:x}
  sta.l $004203
  nop
  nop
  lda.w ~+3
  clc
  adc.l $004216
  sta.w ~+3
  rep #$20
@_{part}:
",
            high1 = high + 1,
            low1 = low + 1,
        );
    }
    s += "  lda.w ~\n  ldx.w ~+2\n  rtl\n";
    s.replace('@', name)
}

/// $18/$1a / $1c/$1e, unsigned: the quotient to $18/$1a and A, X, the
/// remainder to `~`. `hardware`: may use the divider.
pub(crate) fn divu32(name: &str, hardware: bool) -> String {
    let mut s = String::from(
        "@:
  lda.b $1e
  beq @_narrow
  brl @_wide
@_narrow:
",
    );
    if hardware {
        // By a byte: three divisions, the remainder before the next byte.
        s += "  lda.b $1c
  cmp.w #$0100
  bcs @_word
  lda.b $1a
  beq @_byte1
  sta.l $004204
  sep #$20
  lda.b $1c
  sta.l $004206
  rep #$20
  nop
  nop
  nop
  nop
  nop
  nop
  nop
  lda.l $004214
  sta.b $1a
  lda.l $004216
  xba
@_byte1:
  sep #$20
  lda.b $19
  rep #$20
  sta.l $004204
  sep #$20
  lda.b $1c
  sta.l $004206
  nop
  nop
  nop
  nop
  nop
  nop
  nop
  nop
  lda.l $004214
  sta.b $19
  lda.l $004216
  xba
  lda.b $18
  rep #$20
  sta.l $004204
  sep #$20
  lda.b $1c
  sta.l $004206
  rep #$20
  nop
  nop
  nop
  stz.w ~+2
  nop
  lda.l $004216
  sta.w ~
  sep #$20
  lda.l $004214
  sta.b $18
  rep #$20
  lda.b $18
  ldx.b $1a
  rtl
@_word:
";
    }
    // By a word: the remainder fits A. A carry out of it is a 17th bit, and
    // the divisor goes into it then.
    s += "  stz.w ~+2
  lda.b $1a
  cmp.b $1c
  bcs @_high
  stz.b $1a
  bra @_low
@_high:
  lda.w #$0000
  ldy.w #$0010
@_loop1:
  asl.b $1a
  rol a
  bcs @_sub1
  cmp.b $1c
  bcc @_skip1
@_sub1:
  sbc.b $1c
  inc.b $1a
@_skip1:
  dey
  bne @_loop1
@_low:
  ldy.w #$0010
@_loop2:
  asl.b $18
  rol a
  bcs @_sub2
  cmp.b $1c
  bcc @_skip2
@_sub2:
  sbc.b $1c
  inc.b $18
@_skip2:
  dey
  bne @_loop2
  sta.w ~
  lda.b $18
  ldx.b $1a
  rtl
@_wide:
  lda.b $1a
  sta.w ~
  stz.w ~+2
  stz.b $1a
  ldy.w #$0010
@_loop:
  asl.b $18
  rol.w ~
  rol.w ~+2
  lda.w ~
  sec
  sbc.b $1c
  tax
  lda.w ~+2
  sbc.b $1e
  bcc @_skip
  sta.w ~+2
  stx.w ~
  inc.b $18
@_skip:
  dey
  bne @_loop
  lda.b $18
  ldx.b $1a
  rtl
";
    s.replace('@', name)
}

/// A / X, unsigned: the quotient to A, the remainder to X. The quotient of a
/// divisor from 256 up has eight bits, so eight steps give it.
pub(crate) fn divu16(name: &str) -> String {
    "@:
  cpx.w #$0100
  bcs @_soft
  sta.l $004204
  txa
  sep #$20
  sta.l $004206
  rep #$20
  nop
  nop
  nop
  nop
  nop
  nop
  nop
  lda.l $004216
  tax
  lda.l $004214
  rtl
@_soft:
  stx.b $1a
  tax
  xba
  and.w #$ff00
  sta.b $18
  txa
  xba
  and.w #$00ff
  ldx.w #$0008
@_loop:
  asl.b $18
  rol a
  cmp.b $1a
  bcc @_skip
  sbc.b $1a
  inc.b $18
@_skip:
  dex
  bne @_loop
  tax
  lda.b $18
  rtl
"
    .replace('@', name)
}
