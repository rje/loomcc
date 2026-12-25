//! The instructions of the 65816.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// No operand.
    None,
    /// `#n`, as wide as A.
    ImmA,
    /// `#n`, as wide as X and Y.
    ImmX,
    /// `#n`, always a byte.
    Imm8,
    Dp,
    DpX,
    DpY,
    Abs,
    AbsX,
    AbsY,
    Long,
    LongX,
    /// `(d)`, `(d,x)`, `(d),y`, `[d]`, `[d],y`
    IndDp,
    IndDpX,
    IndDpY,
    LongDp,
    LongDpY,
    /// `d,s`, `(d,s),y`
    Stack,
    StackY,
    /// `(a)`, `(a,x)`, `[a]`: jumps
    IndAbs,
    IndAbsX,
    LongAbs,
    Rel8,
    Rel16,
    /// `mvn from, to`
    Banks,
    /// `pea n`: always a word
    Word,
}

use Mode::*;

/// The eight instructions that take everything.
const GROUP: [(&str, u8); 8] = [("ora", 0x00), ("and", 0x20), ("eor", 0x40), ("adc", 0x60), ("sta", 0x80), ("lda", 0xa0), ("cmp", 0xc0), ("sbc", 0xe0)];
const GROUP_MODES: [(Mode, u8); 15] = [
    (IndDpX, 0x01),
    (Stack, 0x03),
    (Dp, 0x05),
    (LongDp, 0x07),
    (ImmA, 0x09),
    (Abs, 0x0d),
    (Long, 0x0f),
    (IndDpY, 0x11),
    (IndDp, 0x12),
    (StackY, 0x13),
    (DpX, 0x15),
    (LongDpY, 0x17),
    (AbsY, 0x19),
    (AbsX, 0x1d),
    (LongX, 0x1f),
];

const PLAIN: [(&str, u8); 63] = [
    ("clc", 0x18),
    ("cld", 0xd8),
    ("cli", 0x58),
    ("clv", 0xb8),
    ("dex", 0xca),
    ("dey", 0x88),
    ("inx", 0xe8),
    ("iny", 0xc8),
    ("nop", 0xea),
    ("pha", 0x48),
    ("phb", 0x8b),
    ("phd", 0x0b),
    ("phk", 0x4b),
    ("php", 0x08),
    ("phx", 0xda),
    ("phy", 0x5a),
    ("pla", 0x68),
    ("plb", 0xab),
    ("pld", 0x2b),
    ("plp", 0x28),
    ("plx", 0xfa),
    ("ply", 0x7a),
    ("rti", 0x40),
    ("rtl", 0x6b),
    ("rts", 0x60),
    ("sec", 0x38),
    ("sed", 0xf8),
    ("sei", 0x78),
    ("stp", 0xdb),
    ("tax", 0xaa),
    ("tay", 0xa8),
    ("tcd", 0x5b),
    ("tad", 0x5b),
    ("tcs", 0x1b),
    ("tas", 0x1b),
    ("tdc", 0x7b),
    ("tda", 0x7b),
    ("tsc", 0x3b),
    ("tsa", 0x3b),
    ("tsx", 0xba),
    ("txa", 0x8a),
    ("txs", 0x9a),
    ("txy", 0x9b),
    ("tya", 0x98),
    ("tyx", 0xbb),
    ("wai", 0xcb),
    ("xba", 0xeb),
    ("swa", 0xeb),
    ("xce", 0xfb),
    ("asl", 0x0a),
    ("lsr", 0x4a),
    ("rol", 0x2a),
    ("ror", 0x6a),
    ("inc", 0x1a),
    ("ina", 0x1a),
    ("dec", 0x3a),
    ("dea", 0x3a),
    ("brk", 0x00),
    ("cop", 0x02),
    ("wdm", 0x42),
    ("phe", 0xf4),
    ("bge", 0xb0),
    ("blt", 0x90),
];

const REST: &[(&str, Mode, u8)] = &[
    ("asl", Dp, 0x06),
    ("asl", DpX, 0x16),
    ("asl", Abs, 0x0e),
    ("asl", AbsX, 0x1e),
    ("rol", Dp, 0x26),
    ("rol", DpX, 0x36),
    ("rol", Abs, 0x2e),
    ("rol", AbsX, 0x3e),
    ("lsr", Dp, 0x46),
    ("lsr", DpX, 0x56),
    ("lsr", Abs, 0x4e),
    ("lsr", AbsX, 0x5e),
    ("ror", Dp, 0x66),
    ("ror", DpX, 0x76),
    ("ror", Abs, 0x6e),
    ("ror", AbsX, 0x7e),
    ("inc", Dp, 0xe6),
    ("inc", DpX, 0xf6),
    ("inc", Abs, 0xee),
    ("inc", AbsX, 0xfe),
    ("dec", Dp, 0xc6),
    ("dec", DpX, 0xd6),
    ("dec", Abs, 0xce),
    ("dec", AbsX, 0xde),
    ("bit", ImmA, 0x89),
    ("bit", Dp, 0x24),
    ("bit", DpX, 0x34),
    ("bit", Abs, 0x2c),
    ("bit", AbsX, 0x3c),
    ("stz", Dp, 0x64),
    ("stz", DpX, 0x74),
    ("stz", Abs, 0x9c),
    ("stz", AbsX, 0x9e),
    ("trb", Dp, 0x14),
    ("trb", Abs, 0x1c),
    ("tsb", Dp, 0x04),
    ("tsb", Abs, 0x0c),
    ("ldx", ImmX, 0xa2),
    ("ldx", Dp, 0xa6),
    ("ldx", DpY, 0xb6),
    ("ldx", Abs, 0xae),
    ("ldx", AbsY, 0xbe),
    ("ldy", ImmX, 0xa0),
    ("ldy", Dp, 0xa4),
    ("ldy", DpX, 0xb4),
    ("ldy", Abs, 0xac),
    ("ldy", AbsX, 0xbc),
    ("stx", Dp, 0x86),
    ("stx", DpY, 0x96),
    ("stx", Abs, 0x8e),
    ("sty", Dp, 0x84),
    ("sty", DpX, 0x94),
    ("sty", Abs, 0x8c),
    ("cpx", ImmX, 0xe0),
    ("cpx", Dp, 0xe4),
    ("cpx", Abs, 0xec),
    ("cpy", ImmX, 0xc0),
    ("cpy", Dp, 0xc4),
    ("cpy", Abs, 0xcc),
    ("rep", Imm8, 0xc2),
    ("sep", Imm8, 0xe2),
    ("brk", Imm8, 0x00),
    ("cop", Imm8, 0x02),
    ("wdm", Imm8, 0x42),
    ("pea", Word, 0xf4),
    ("pei", IndDp, 0xd4),
    ("per", Rel16, 0x62),
    ("brl", Rel16, 0x82),
    ("bra", Rel8, 0x80),
    ("bcc", Rel8, 0x90),
    ("bcs", Rel8, 0xb0),
    ("blt", Rel8, 0x90),
    ("bge", Rel8, 0xb0),
    ("beq", Rel8, 0xf0),
    ("bne", Rel8, 0xd0),
    ("bmi", Rel8, 0x30),
    ("bpl", Rel8, 0x10),
    ("bvc", Rel8, 0x50),
    ("bvs", Rel8, 0x70),
    ("jmp", Abs, 0x4c),
    ("jmp", IndAbs, 0x6c),
    ("jmp", IndAbsX, 0x7c),
    ("jmp", LongAbs, 0xdc),
    ("jmp", Long, 0x5c),
    ("jml", Long, 0x5c),
    ("jml", LongAbs, 0xdc),
    ("jml", IndAbs, 0xdc),
    ("jsr", Abs, 0x20),
    ("jsr", IndAbsX, 0xfc),
    ("jsr", Long, 0x22),
    ("jsl", Long, 0x22),
    ("mvn", Banks, 0x54),
    ("mvp", Banks, 0x44),
];

/// The byte for an instruction with this kind of operand.
pub fn opcode(name: &str, mode: Mode) -> Option<u8> {
    if mode == None {
        return PLAIN.iter().find(|p| p.0 == name).map(|p| p.1).filter(|_| !matches!(name, "bge" | "blt" | "phe"));
    }
    if let Some((_, row)) = GROUP.iter().find(|g| g.0 == name) {
        let c = GROUP_MODES.iter().find(|m| m.0 == mode)?.1;
        return (name != "sta" || mode != ImmA).then_some(row + c);
    }
    REST.iter().find(|r| r.0 == name && r.1 == mode).map(|r| r.2)
}

pub fn exists(name: &str) -> bool {
    PLAIN.iter().any(|p| p.0 == name) || GROUP.iter().any(|g| g.0 == name) || REST.iter().any(|r| r.0 == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_256_are_there_once() {
        let mut seen = [0; 256];
        let modes = [
            None, ImmA, ImmX, Imm8, Dp, DpX, DpY, Abs, AbsX, AbsY, Long, LongX, IndDp, IndDpX, IndDpY, LongDp, LongDpY, Stack, StackY, IndAbs, IndAbsX,
            LongAbs, Rel8, Rel16, Banks, Word,
        ];
        let mut names: Vec<&str> = PLAIN.iter().map(|p| p.0).chain(GROUP.iter().map(|g| g.0)).chain(REST.iter().map(|r| r.0)).collect();
        names.sort();
        names.dedup();
        // Other names for the same instruction.
        let again = ["tad", "tas", "tda", "tsa", "swa", "ina", "dea", "bge", "blt"];
        for n in names.into_iter().filter(|n| !again.contains(n)) {
            for m in modes {
                // brk, cop and wdm have a byte that may be left out; jumps
                // over banks have two names.
                let twice = matches!((n, m), ("brk" | "cop" | "wdm", None) | ("jmp" | "jsr", Long) | ("jml", LongAbs | IndAbs));
                if let Some(c) = opcode(n, m).filter(|_| !twice) {
                    seen[c as usize] += 1;
                }
            }
        }
        assert!(seen.iter().all(|n| *n == 1), "{:x?}", seen.iter().enumerate().filter(|(_, n)| **n != 1).collect::<Vec<_>>());
    }
}
