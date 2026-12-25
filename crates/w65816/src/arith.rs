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
pub(crate) fn mul32(name: &str, words: &str) -> String {
    let mut s = String::from("@:\n  stz.w ~\n");
    for (low, high, part) in [(0x18, 0x1e, "a"), (0x1c, 0x1a, "b")] {
        // ~ += low word of (word at `low`) * (word at `high`).
        s += &format!(
            "  lda.b ${high:x}
  beq @_{part}
  inc a
  bne @_{part}1
  lda.w ~
  sec
  sbc.b ${low:x}
  sta.w ~
  bra @_{part}
@_{part}1:
  sep #$20
  lda.b ${low:x}
  sta.l $004202
  lda.b ${high:x}
  sta.l $004203
  rep #$20
  nop
  lda.w ~
  clc
  adc.l $004216
  sta.w ~
  sep #$20
  lda.b ${high1:x}
  sta.l $004203
  nop
  nop
  lda.w ~+1
  clc
  adc.l $004216
  sta.w ~+1
  lda.b ${low1:x}
  sta.l $004202
  lda.b ${high:x}
  sta.l $004203
  nop
  nop
  lda.w ~+1
  clc
  adc.l $004216
  sta.w ~+1
  rep #$20
@_{part}:
",
            high1 = high + 1,
            low1 = low + 1,
        );
    }
    s += "  lda.b $18
  ldx.b $1c
  jsl %
  tay
  txa
  clc
  adc.w ~
  tax
  tya
  rtl
";
    s.replace('@', name).replace('%', words)
}

/// A * X to A (low) and X (high). A word written to $4202 sets both factors,
/// so that bytes laid out for it need no 8-bit mode; one written to $4203
/// also reaches $4204, which means nothing until $4206 is written.
pub(crate) fn mul_wide(name: &str, signed: bool) -> String {
    // $18: a, $1a: b, $1c: the low bytes of both, $1e: b's high byte.
    let mut s = String::from(
        "@:
  sta.b $18
  sta.b $1c
  stx.b $1a
  stx.b $1d
  lda.b $1c
  sta.l $004202
  ldy.b $1e
  lda.l $004216
  tax
  tya
  sta.l $004203
  nop
  nop
  lda.l $004216
  tay
  lda.b $19
  sta.l $004202
  tya
  clc
  adc.l $004216
  tay
  lda.b $1b
  sta.l $004203
",
    );
    // X: low * low, Y and C: the two products in the middle, which go to
    // $1c-$1e. A negative factor counts 65536 times the other too much.
    s += "  sty.b $1c
  lda.w #$0000
  rol a
  sta.b $1e
";
    if signed {
        s += "  lda.w #$0000
  ldy.b $18
  bpl @_a
  lda.b $1a
@_a:
  ldy.b $1a
  bpl @_b
  clc
  adc.b $18
@_b:
  sta.b $18
";
    }
    s += "  stz.b $1a
  txa
  clc
  adc.b $1b
  tay
  lda.b $1d
  adc.l $004216
";
    if signed {
        s += "  sec\n  sbc.b $18\n";
    }
    s += "  tax\n  tya\n  rtl\n";
    s.replace('@', name)
}

/// A * X, below 256, to A (low) and X (high): of a negative A the multiplier
/// makes 65536 * X too much.
pub(crate) fn mul_wide_byte(name: &str, signed: bool) -> String {
    // $18: a, $1a: b, $1c: a's low byte and b, and then the product.
    let sign = "  ldy.b $18
  bpl @_a
  lda.b $1e
  sec
  sbc.b $1a
  sta.b $1e
@_a:
";
    let s = format!(
        "@:
  sta.b $18
  sta.b $1c
  stx.b $1a
  stx.b $1d
  lda.b $1c
  sta.l $004202
  ldy.b $19
  lda.l $004216
  sta.b $1c
  tya
  sta.l $004202
  stz.b $1e
  clc
  lda.b $1d
  adc.l $004216
  sta.b $1d
{}  ldx.b $1e
  lda.b $1c
  rtl
",
        if signed { sign } else { "" }
    );
    s.replace('@', name)
}

/// Bits 8 to 23 of A * X, below 256, to A. Of the first product the upper
/// byte is read, together with what is at $4218.
pub(crate) fn mul_middle_byte(name: &str, signed: bool) -> String {
    // b is at $1a, so without the byte below the word at $19 is 256 * b.
    let sign = "  ldy.b $18
  bpl @_a
  stz.b $18
  sec
  sbc.b $19
@_a:
";
    let s = format!(
        "@:
  sta.b $18
  sta.b $1c
  stx.b $1a
  stx.b $1d
  lda.b $1c
  sta.l $004202
  ldy.b $19
  lda.l $004217
  and.w #$00ff
  tax
  tya
  sta.l $004202
  clc
  txa
  adc.l $004216
{}  rtl
",
        if signed { sign } else { "" }
    );
    s.replace('@', name)
}

/// Bits 8 to 23 of A * X to A: the upper byte of low * low, the two products in
/// the middle, and the lower byte of high * high on top. What a product has
/// beyond that does not matter, nor does a carry.
pub(crate) fn mul_middle(name: &str, signed: bool) -> String {
    // A negative factor counts 256 times the other too much here.
    let top = if signed {
        "  sep #$20
  lda.l $004216
  ldy.b $18
  bpl @_a
  sec
  sbc.b $1a
@_a:
  ldy.b $1a
  bpl @_b
  sec
  sbc.b $18
@_b:
  clc
  adc.b $1d
  xba
  lda.b $1c
  rep #$20
"
    } else {
        "  lda.l $004215
  and.w #$ff00
  clc
  adc.b $1c
"
    };
    let s = format!(
        "@:
  sta.b $18
  sta.b $1c
  stx.b $1a
  stx.b $1d
  lda.b $1c
  sta.l $004202
  ldy.b $1e
  lda.l $004217
  and.w #$00ff
  tax
  tya
  sta.l $004203
  clc
  txa
  adc.l $004216
  tax
  lda.b $19
  sta.l $004202
  clc
  txa
  adc.l $004216
  tax
  lda.b $1b
  sta.l $004203
  stx.b $1c
{top}  rtl
"
    );
    s.replace('@', name)
}

/// `n` steps of a division of A and the word at `low` by the one at `by`, below
/// $8000 or more than A gets: the last quotient bit comes and goes in C.
fn steps(label: &str, low: &str, by: &str, n: u32) -> String {
    (0..n).map(|k| format!("  rol.b {low}\n  rol a\n  cmp.b {by}\n  bcc {label}{k}\n  sbc.b {by}\n{label}{k}:\n")).collect()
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
    // By a word: the remainder fits A. The bits of the quotient go in as the
    // dividend's go out. That of the high words is a byte, unless bytes were
    // not dealt with above.
    s += "  stz.w ~+2
  lda.b $1a
  cmp.b $1c
  bcs @_high
  stz.b $1a
  bra @_low
@_high:
";
    s += if hardware {
        "  tax
  xba
  and.w #$ff00
  sta.b $1a
  txa
  xba
  and.w #$00ff
  clc
  ldy.w #$0002
@_loop1:
"
    } else {
        "  lda.w #$0000
  clc
  ldy.w #$0004
@_loop1:
"
    };
    s += &steps("@_s", "$1a", "$1c", 4);
    s += "  dey
  bne @_loop1
  rol.b $1a
@_low:
  ldy.b $1c
  bmi @_large
  clc
  ldy.w #$0004
@_loop2:
";
    s += &steps("@_t", "$18", "$1c", 4);
    // Twice the remainder may be a 17-bit number when the divisor has its
    // highest bit.
    s += "  dey
  bne @_loop2
  rol.b $18
  sta.w ~
  lda.b $18
  ldx.b $1a
  rtl
@_large:
  ldy.w #$0010
@_loop3:
  asl.b $18
  rol a
  bcs @_sub
  cmp.b $1c
  bcc @_skip3
@_sub:
  sbc.b $1c
  inc.b $18
@_skip3:
  dey
  bne @_loop3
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
    let mut s = String::from(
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
  clc
",
    );
    s += &steps("@_s", "$18", "$1a", 8);
    s += "  tax
  lda.b $18
  rol a
  rtl
";
    s.replace('@', name)
}
