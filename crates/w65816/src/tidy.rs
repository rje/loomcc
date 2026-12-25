//! Clean-up of a function's finished instructions, by what later ones read.
//!
//! Selection goes forward, one IR instruction at a time, and cannot know
//! whether a value it leaves in A is wanted. Here every register, flag,
//! direct-page byte and word of the function's own frame has its liveness, so `lda n / inc a / sta n` can be
//! `inc n`, and what nothing reads can go.

use crate::alloc::Home;
use crate::asm::{invert_branch, is_cond_branch, Expr, Line, Mode};
use crate::FuncInfo;
use loomcc_ir::{Func, IrTy};
use std::collections::{HashMap, HashSet};

/// A set of registers, flags, direct-page bytes $00-$2F and, from `FRAME` on,
/// words of the function's frame.
pub type Set = u128;
/// A's lower half, the upper one, and both.
const LOW: Set = 1 << 48;
const HIGH: Set = 1 << 54;
const A: Set = LOW | HIGH;
const X: Set = 1 << 49;
const Y: Set = 1 << 50;
const C: Set = 1 << 51;
/// N and Z.
const NZ: Set = 1 << 52;
const V: Set = 1 << 53;
const DP: Set = (1 << 48) - 1;
const FRAME: u32 = 64;
const ALL: Set = Set::MAX;

/// What a function's caller looks at: the result in registers and, when code
/// of 816-tcc or assembly calls it, in that compiler's words too.
pub fn results(f: &Func, abi_entry: bool) -> Set {
    match f.ret {
        None => 0,
        Some(IrTy::I32 | IrTy::Ptr) if abi_entry => A | X | Y | dp(0, 6),
        Some(_) if abi_entry => A | X | Y | dp(0, 2),
        Some(IrTy::I32 | IrTy::Ptr) => A | X,
        Some(_) => A,
    }
}

fn dp(d: u8, n: u32) -> Set {
    (0..n).map(|k| d as u32 + k).filter(|b| *b < 48).fold(0, |s, b| s | 1 << b)
}

/// What each of the module's functions takes, by the label of its body: the
/// registers and words its parameters live in. Those with a frame on the
/// hardware stack are left out.
pub fn taken(funcs: &HashMap<String, FuncInfo>) -> HashMap<String, Set> {
    let place = |h: &Home| match h {
        Home::Dp(d) => dp(*d, 4),
        Home::X => X,
        Home::Y => Y,
        Home::None | Home::Frame(_) => 0,
    };
    let known = funcs.values().filter(|i| i.dyn_frame.is_none());
    known.map(|i| (i.body_label.clone(), i.param_homes.iter().flatten().chain(&i.sret_home).fold(0, |s, h| s | place(h)))).collect()
}

/// The words of a function's static frame in which its values live. No pointer
/// goes there and no other function reads them; arrays and what has an address
/// are not among them.
#[derive(Default)]
pub struct Frame {
    symbol: String,
    /// By the word's place in the frame, its number in a `Set`.
    words: HashMap<i64, u32>,
}

impl Frame {
    pub fn of(f: &Func, homes: &[Home], symbol: String) -> Frame {
        let mut at: Vec<i64> = vec![];
        for (v, h) in f.vregs.iter().zip(homes) {
            if let Home::Frame(o) = *h {
                at.extend((0..v.size().div_ceil(2).max(1)).map(|k| (o + 2 * k) as i64));
            }
        }
        at.sort_unstable();
        at.dedup();
        // (Every word is apart from the others, or it is not simple.)
        let simple = at.windows(2).all(|w| w[1] - w[0] >= 2);
        let words = if simple { at.into_iter().take((Set::BITS - FRAME) as usize).zip(FRAME..).collect() } else { HashMap::new() };
        Frame { symbol, words }
    }

    /// The words that an operand of so many bytes touches, and whether it is
    /// one of them, whole. (`x >> 8` is read from the middle of two.)
    fn words(&self, mode: &Mode, bytes: i64) -> Option<(Set, bool)> {
        let Mode::Abs(Expr::Sym(n, at)) = mode else { return None };
        if *n != self.symbol {
            return None;
        }
        let touched = (at - 1..at + bytes).filter_map(|o| self.words.get(&o)).fold(0, |s, w| s | 1 << w);
        (touched != 0).then_some((touched, bytes == 2 && touched.count_ones() == 1 && self.words.contains_key(at)))
    }
}

/// What is known of the code around a function.
#[derive(Clone, Copy)]
pub struct Outside<'a> {
    /// See `results`.
    pub results: Set,
    /// See `taken`.
    pub taken: &'a HashMap<String, Set>,
    pub frame: &'a Frame,
}

/// Is this one of the module's helpers in `helper_text`, and not the one that
/// calls through a pointer?
pub fn arithmetic(label: &str) -> bool {
    label.starts_with("lcc_") && !label.starts_with("lcc_jslr10")
}

/// What an instruction reads and what it certainly overwrites. `narrow`: A
/// has 8 bits.
fn effect(mnem: &str, mode: &Mode, narrow: bool, outside: Outside) -> (Set, Set) {
    let index = matches!(mnem, "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy");
    let width = if narrow && !index { 1 } else { 2 };
    // Reads of the address; the direct-page bytes of the operand itself.
    let frame = outside.frame.words(mode, width as i64);
    let (mut uses, place) = match mode {
        Mode::Dp(d) => (0, dp(*d, width)),
        Mode::DpX(_) => (X, 0),
        Mode::DpInd(d) => (dp(*d, 2), 0),
        Mode::DpIndY(d) => (dp(*d, 2) | Y, 0),
        Mode::DpIndLong(d) => (dp(*d, 3), 0),
        Mode::DpIndLongY(d) => (dp(*d, 3) | Y, 0),
        Mode::AbsX(_) | Mode::LongX(_) => (X, 0),
        Mode::AbsY(_) => (Y, 0),
        _ => (0, frame.map_or(0, |f| f.0)),
    };
    // (Half a word of the frame is not all of it.)
    let kept = if frame.is_some_and(|f| !f.1) { 0 } else { place };
    // An address in $0000-$00FF is direct page too, and so may be `d,x`.
    let vague = match mode {
        Mode::DpX(_) | Mode::AbsX(Expr::Num(_)) | Mode::AbsY(Expr::Num(_)) => DP,
        Mode::Abs(Expr::Num(n)) if n & 0xffff < 0x100 => DP,
        _ => 0,
    };
    // In 8 bits the upper half of A is neither read nor written.
    let a = if narrow { LOW } else { A };
    let load = place | vague;
    let (reads, writes) = match mnem {
        "lda" => (load, a | NZ),
        "ldx" => (load, X | NZ),
        "ldy" => (load, Y | NZ),
        "sta" => (a, kept),
        "stx" => (X, kept),
        "sty" => (Y, kept),
        "stz" => (0, kept),
        "and" | "ora" | "eor" => (a | load, a | NZ),
        "adc" | "sbc" => (a | C | load, a | NZ | C | V),
        "cmp" => (a | load, NZ | C),
        "cpx" => (X | load, NZ | C),
        "cpy" => (Y | load, NZ | C),
        // (With a constant only Z changes.)
        "bit" if matches!(mode, Mode::Imm(_)) => (a, 0),
        "bit" => (a | load, NZ | V),
        "inc" | "dec" if *mode == Mode::Acc => (a, a | NZ),
        "asl" | "lsr" if *mode == Mode::Acc => (a, a | NZ | C),
        "rol" | "ror" if *mode == Mode::Acc => (a | C, a | NZ | C),
        "inc" | "dec" => (load, kept | NZ),
        "asl" | "lsr" => (load, kept | NZ | C),
        "rol" | "ror" => (load | C, kept | NZ | C),
        "inx" | "dex" => (X, X | NZ),
        "iny" | "dey" => (Y, Y | NZ),
        "tax" => (A, X | NZ),
        "tay" => (A, Y | NZ),
        "txa" => (X, a | NZ),
        "tya" => (Y, a | NZ),
        "txy" => (X, Y | NZ),
        "tyx" => (Y, X | NZ),
        "xba" => (A, A | NZ),
        "clc" | "sec" => (0, C),
        "clv" => (0, V),
        // The status register's other bits: which flags they set is plain.
        "sep" | "rep" => match mode {
            Mode::Imm(Expr::Num(0x20)) => (0, 0),
            _ => (ALL, 0),
        },
        "nop" => (0, 0),
        "pha" => (a, 0),
        "phx" => (X, 0),
        "phy" => (Y, 0),
        "pla" => (0, a | NZ),
        "plx" => (0, X | NZ),
        "ply" => (0, Y | NZ),
        "phb" | "pea" => (0, 0),
        "plb" => (0, NZ),
        "bra" | "brl" | "jmp" => (0, 0),
        "bcc" | "bcs" => (C, 0),
        "beq" | "bne" | "bmi" | "bpl" => (NZ, 0),
        "bvc" | "bvs" => (V, 0),
        "rtl" => (outside.results, 0),
        // (After a jump nothing of ours is of use.)
        "jsl" | "jml" => match mode {
            // Arithmetic, which has its own words, $18 to $1F.
            Mode::Label(l) if arithmetic(l) => (A | X | Y | dp(0x18, 8), 0),
            Mode::Label(l) => outside.taken.get(l).map_or((ALL, 0), |t| (*t, A | X | Y | C | NZ | V)),
            _ => (ALL, 0),
        },
        // Calls and all that is not in the list.
        _ => (ALL, 0),
    };
    uses |= reads;
    (uses, writes)
}

/// Where control goes after a line, as line numbers; None: anywhere.
pub fn next(lines: &[Line], labels: &HashMap<String, usize>, k: usize) -> Option<Vec<usize>> {
    let after = (k + 1 < lines.len()).then_some(k + 1);
    match &lines[k] {
        Line::Inst { mnem: "rtl" | "rts" | "rti", .. } => Some(vec![]),
        Line::Inst { mnem, mode: Mode::Label(l), .. } if is_cond_branch(mnem) => Some(vec![after?, *labels.get(l)?]),
        Line::Inst { mnem: "bra" | "brl" | "jmp", mode: Mode::Label(l), .. } => Some(vec![*labels.get(l)?]),
        Line::Inst { mnem: "jmp" | "jml", .. } | Line::Raw(_) | Line::Data(..) => None,
        _ => Some(vec![after?]),
    }
}

/// Whether A has 8 bits before each line. The code that branches to a label
/// has the width that the code before the label has.
fn widths(lines: &[Line]) -> Vec<bool> {
    let mut narrow = false;
    let mut out = Vec::with_capacity(lines.len());
    for l in lines {
        out.push(narrow);
        match l {
            Line::Inst { mnem: "sep", mode: Mode::Imm(Expr::Num(n)), .. } if n & 0x20 != 0 => narrow = true,
            Line::Inst { mnem: "rep", mode: Mode::Imm(Expr::Num(n)), .. } if n & 0x20 != 0 => narrow = false,
            _ => {}
        }
    }
    out
}

/// What is live after each line.
fn liveness(lines: &[Line], narrow: &[bool], outside: Outside) -> Vec<Set> {
    let labels: HashMap<String, usize> =
        lines.iter().enumerate().filter_map(|(k, l)| if let Line::Label(n) = l { Some((n.clone(), k)) } else { None }).collect();
    let last = |k: usize| matches!(&lines[k], Line::Inst { mnem: "jml", mode: Mode::Label(l), .. } if outside.taken.contains_key(l));
    let nexts: Vec<Option<Vec<usize>>> = (0..lines.len()).map(|k| if last(k) { Some(vec![]) } else { next(lines, &labels, k) }).collect();
    let effects: Vec<(Set, Set)> =
        lines.iter().zip(narrow).map(|(l, &n)| if let Line::Inst { mnem, mode, .. } = l { effect(mnem, mode, n, outside) } else { (0, 0) }).collect();
    let mut before = vec![0; lines.len()];
    let mut after = vec![0; lines.len()];
    loop {
        let mut changed = false;
        for k in (0..lines.len()).rev() {
            after[k] = nexts[k].as_ref().map_or(ALL, |n| n.iter().fold(0, |s, &j| s | before[j]));
            let live = effects[k].0 | after[k] & !effects[k].1;
            changed |= live != before[k];
            before[k] = live;
        }
        if !changed {
            return after;
        }
    }
}

/// The labels of blocks that nothing goes to. (Other functions go to a
/// function's own labels.)
fn unnamed(lines: &[Line]) -> Vec<bool> {
    let mut named: HashSet<&str> = HashSet::new();
    let mut other = String::new();
    for l in lines.iter() {
        match l {
            Line::Inst { mode: Mode::Label(n), .. } => _ = named.insert(n),
            Line::Raw(t) | Line::Data(t, _) => other.push_str(t),
            _ => {}
        }
    }
    lines.iter().map(|l| matches!(l, Line::Label(n) if n.starts_with("__") && !named.contains(n.as_str()) && !other.contains(n.as_str()))).collect()
}

/// Loads of a word of direct page or the frame that A holds already.
fn loaded_again(lines: &[Line], narrow: &[bool], live: &[Set], gone: &mut [bool], frame: &Frame) {
    // The words that A equals, by their first byte, and whether N and Z tell
    // of it.
    let (mut same, mut flags): (Set, bool) = (0, false);
    let unnamed = unnamed(lines);
    // A word, and with those that overlap it.
    let place = |mode: &Mode| match mode {
        Mode::Dp(d) => Some((dp(*d, 1), dp(*d, 2) | if *d > 0 { dp(*d - 1, 1) } else { 0 })),
        _ => frame.words(mode, 2).map(|(w, whole)| (if whole { w } else { 0 }, w)),
    };
    for k in 0..lines.len() {
        let Line::Inst { mnem, mode, .. } = &lines[k] else {
            if !unnamed[k] {
                same = 0;
            }
            continue;
        };
        if gone[k] {
            continue;
        }
        if let Some((word, around)) = place(mode) {
            match *mnem {
                "lda" if same & word != 0 && (flags && !narrow[k] || live[k] & NZ == 0) => gone[k] = true,
                "lda" if !narrow[k] => (same, flags) = (word, true),
                "sta" if !narrow[k] => same = same & !around | word,
                "sta" | "stx" | "sty" | "stz" | "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" => {
                    same &= !around;
                    flags &= mnem.starts_with("st");
                }
                "ldx" | "ldy" | "cpx" | "cpy" | "cmp" | "bit" => flags = false,
                _ => (same, flags) = (0, false),
            }
            continue;
        }
        match (*mnem, mode) {
            ("sta" | "stx" | "sty" | "stz", Mode::DpInd(_) | Mode::DpIndY(_) | Mode::DpIndLong(_) | Mode::DpIndLongY(_)) => {}
            ("sta" | "stx" | "sty" | "stz", Mode::Abs(Expr::Sym(..)) | Mode::AbsX(Expr::Sym(..)) | Mode::AbsY(Expr::Sym(..))) => {}
            ("sta", Mode::Long(Expr::Sym(..)) | Mode::LongX(Expr::Sym(..))) => {}
            ("tax" | "tay", _) => flags = !narrow[k],
            ("ldx" | "ldy" | "cpx" | "cpy" | "cmp" | "inx" | "iny" | "dex" | "dey" | "txy" | "tyx", _) => flags = false,
            ("bit", _) => flags = false,
            ("clc" | "sec" | "nop" | "sep" | "rep", _) => {}
            (m, _) if is_cond_branch(m) => {}
            _ => (same, flags) = (0, false),
        }
    }
}

/// Work in 16 bits of which only the lower half goes on into an 8-bit section
/// is done in that section: `sep` moves up over it. Where it gets to a `rep`,
/// both can go.
fn narrow_before(lines: &mut Vec<Line>, live: &[Set], volatile: &HashSet<String>) -> bool {
    let sep = |l: &Line| matches!(l, Line::Inst { mnem: "sep", mode: Mode::Imm(Expr::Num(0x20)), .. });
    let rep = |l: &Line| matches!(l, Line::Inst { mnem: "rep", mode: Mode::Imm(Expr::Num(0x20)), .. });
    // The byte `off` further on: of a word that may be read in part.
    let byte = |m: &Mode, off: i64| -> Option<Mode> {
        let next = |e: &Expr| match e {
            Expr::Sym(n, o) if !volatile.contains(n) => Some(Expr::Sym(n.clone(), o + off)),
            _ => None,
        };
        Some(match m {
            Mode::Dp(d) => Mode::Dp(d + off as u8),
            Mode::Abs(e) => Mode::Abs(next(e)?),
            Mode::AbsX(e) => Mode::AbsX(next(e)?),
            Mode::AbsY(e) => Mode::AbsY(next(e)?),
            Mode::Long(e) => Mode::Long(next(e)?),
            Mode::LongX(e) => Mode::LongX(next(e)?),
            Mode::Imm(Expr::Num(n)) => Mode::Imm(Expr::Num(n >> (8 * off) & 0xff)),
            _ => return None,
        })
    };
    // Before the line A is a byte, by the `and` that its shifts come after.
    let small = |lines: &[Line], k: usize| {
        let and = lines[..k].iter().rev().find(|l| !matches!(l, Line::Inst { mnem: "lsr", mode: Mode::Acc, .. }));
        matches!(and, Some(Line::Inst { mnem: "and", mode: Mode::Imm(Expr::Num(n)), .. }) if *n & 0xffff < 0x100)
    };
    let mut did = false;
    // (From the last one on, so that `live` goes on telling of the lines before.)
    for e in (0..lines.len()).rev() {
        if !sep(&lines[e]) || live[e] & (HIGH | NZ | C | V) != 0 {
            continue;
        }
        // What the lines before become, last to first.
        let mut new: Vec<Line> = vec![];
        let mut start = e;
        // Is there anything that gets shorter?
        let mut gain = false;
        while start > 0 {
            let k = start - 1;
            let Line::Inst { mnem, mode, at, .. } = &lines[k] else { break };
            let line = |mnem, mode| Line::Inst { mnem, mode, wide_imm: false, at: *at };
            let flags_dead = live[k] & (C | V) == 0;
            match (*mnem, mode) {
                ("lda", m) => {
                    let Some(m) = byte(m, 0) else { break };
                    new.push(line("lda", m));
                    gain = true;
                }
                ("and", Mode::Imm(Expr::Num(n))) if n & 0xff == 0xff => gain = true,
                ("ora" | "eor", Mode::Imm(Expr::Num(n))) if n & 0xff == 0 => gain = true,
                ("and" | "ora" | "eor", m) => {
                    let Some(m) = byte(m, 0) else { break };
                    new.push(line(mnem, m));
                    gain = true;
                }
                ("adc" | "sbc", m) if flags_dead => {
                    let Some(m) = byte(m, 0) else { break };
                    new.push(line(mnem, m));
                    gain = true;
                }
                ("asl", Mode::Acc) if flags_dead => new.push(lines[k].clone()),
                ("lsr", Mode::Acc) if flags_dead && small(lines, k) => new.push(lines[k].clone()),
                ("sta", Mode::Dp(d)) if live[k] & dp(d + 1, 1) == 0 => new.push(lines[k].clone()),
                ("inc" | "dec", Mode::Acc) => new.push(lines[k].clone()),
                ("clc" | "sec" | "txa" | "tya", _) => new.push(lines[k].clone()),
                ("ldx" | "ldy" | "stx" | "sty" | "inx" | "iny" | "dex" | "dey" | "txy" | "tyx", _) => new.push(lines[k].clone()),
                // The other half of a word is a byte of its own.
                ("xba", _) => {
                    let Some(Line::Inst { mnem: "lda", mode: m, at, .. }) = (k > 0).then(|| &lines[k - 1]) else { break };
                    let Some(mode) = byte(m, 1) else { break };
                    new.push(Line::Inst { mnem: "lda", mode, wide_imm: false, at: *at });
                    gain = true;
                    start -= 1;
                }
                _ => break,
            }
            start -= 1;
        }
        if !gain {
            continue;
        }
        let all = start > 0 && rep(&lines[start - 1]);
        // (Nothing is won by moving over what takes no less.)
        while !all && matches!(new.last(), Some(Line::Inst { mode: Mode::Implied | Mode::Acc, .. })) && new.len() == e - start {
            new.pop();
            start += 1;
        }
        new.reverse();
        let from = if all {
            start - 1
        } else {
            new.insert(0, lines[e].clone());
            start
        };
        lines.splice(from..=e, new);
        did = true;
    }
    did
}

/// Numbers for a register that has them, or that another one has, or that are
/// a step from what it has: `lda #1 / sta m / lda #2` is `lda #1 / sta m / inc a`.
fn numbers_again(lines: &mut Vec<Line>, narrow: &[bool], live: &[Set], outside: Outside) -> bool {
    // The halves of A, X and Y, where known.
    #[derive(Default, Clone, Copy)]
    struct Now {
        low: Option<u8>,
        high: Option<u8>,
        x: Option<u16>,
        y: Option<u16>,
    }
    let mut now = Now::default();
    let mut gone = vec![false; lines.len()];
    let mut did = false;
    for k in 0..lines.len() {
        let Line::Inst { mnem, mode, at, .. } = &lines[k] else {
            now = Now::default();
            continue;
        };
        let (at, quiet) = (*at, live[k] & NZ == 0);
        let a = now.low.zip(now.high).map(|(l, h)| u16::from_le_bytes([l, h]));
        let new = match (*mnem, mode) {
            ("lda", Mode::Imm(Expr::Num(n))) => {
                let mask = if narrow[k] { 0xff } else { 0xffff };
                let n = *n as u16 & mask;
                let has = if narrow[k] { now.low.map(u16::from) } else { a };
                now.low = Some(n as u8);
                now.high = if narrow[k] { now.high } else { Some((n >> 8) as u8) };
                match has {
                    Some(v) if v == n && quiet => None,
                    Some(v) if v < mask && v + 1 == n => Some(("inc", Mode::Acc)),
                    Some(v) if v.wrapping_sub(1) == n && v != 0 => Some(("dec", Mode::Acc)),
                    Some(v) if v != 0 && v << 1 & mask == n && live[k] & C == 0 => Some(("asl", Mode::Acc)),
                    _ if !narrow[k] && now.x == Some(n) => Some(("txa", Mode::Implied)),
                    _ if !narrow[k] && now.y == Some(n) => Some(("tya", Mode::Implied)),
                    _ => continue,
                }
            }
            ("ldx" | "ldy", Mode::Imm(Expr::Num(n))) => {
                let n = *n as u16;
                let to_x = *mnem == "ldx";
                let (has, other) = if to_x { (now.x, now.y) } else { (now.y, now.x) };
                *if to_x { &mut now.x } else { &mut now.y } = Some(n);
                let pick = |x, y| Some((if to_x { x } else { y }, Mode::Implied));
                match has {
                    Some(v) if v == n && quiet => None,
                    Some(v) if v.checked_add(1) == Some(n) => pick("inx", "iny"),
                    Some(v) if v.checked_sub(1) == Some(n) => pick("dex", "dey"),
                    _ if a == Some(n) => pick("tax", "tay"),
                    _ if other == Some(n) => pick("tyx", "txy"),
                    _ => continue,
                }
            }
            ("tax", _) => {
                now.x = a;
                continue;
            }
            ("tay", _) => {
                now.y = a;
                continue;
            }
            ("inc" | "dec", Mode::Acc) if !narrow[k] && a.is_some() => {
                let step = if *mnem == "inc" { 1 } else { 0xffff };
                [now.low, now.high] = a.unwrap().wrapping_add(step).to_le_bytes().map(Some);
                continue;
            }
            _ => {
                let (reads, writes) = effect(mnem, mode, narrow[k], outside);
                if reads == ALL || *mnem == "jsl" {
                    now = Now::default();
                }
                now.low = now.low.filter(|_| writes & LOW == 0);
                now.high = now.high.filter(|_| writes & HIGH == 0);
                now.x = now.x.filter(|_| writes & X == 0);
                now.y = now.y.filter(|_| writes & Y == 0);
                continue;
            }
        };
        did = true;
        match new {
            Some((mnem, mode)) => lines[k] = Line::Inst { mnem, mode, wide_imm: false, at },
            None => gone[k] = true,
        }
    }
    let mut k = 0;
    lines.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    did
}

/// The loops of a single block: the lines of the label and of the branch.
/// Nothing else goes to the label but the line before it.
fn small_loops(lines: &[Line]) -> Vec<(usize, usize)> {
    let to = |l: &Line| match l {
        Line::Inst { mode: Mode::Label(n), .. } => Some(n.clone()),
        _ => None,
    };
    let mut out = vec![];
    for (start, l) in lines.iter().enumerate().skip(1) {
        let Line::Label(name) = l else { continue };
        let Some(end) = lines[start + 1..].iter().position(|l| !matches!(l, Line::Inst { .. }) || to(l).is_some()) else { continue };
        let end = start + 1 + end;
        let comes_back = matches!(&lines[end], Line::Inst { mnem, mode: Mode::Label(n), .. } if is_cond_branch(mnem) && n == name);
        let alone = lines.iter().filter(|l| to(l).as_ref() == Some(name)).count() == 1 && lines.iter().all(|l| !matches!(l, Line::Raw(_) | Line::Data(..)));
        let entered = matches!(&lines[start - 1], Line::Inst { mnem, .. } if !matches!(*mnem, "bra" | "brl" | "jmp" | "jml" | "rtl" | "rts" | "rti"));
        if comes_back && alone && entered {
            out.push((start, end));
        }
    }
    out
}

/// A small loop that works in 8 bits and steps an index stays in 8 bits: `txa /
/// adc #4 / tax` is four `inx`. And a number that it loads in each pass, with
/// nothing else in A, is loaded once.
fn settle_loops(lines: &mut Vec<Line>, narrow: &[bool], live: &[Set], outside: Outside) -> bool {
    let is = |l: &Line, m: &str| matches!(l, Line::Inst { mnem, mode: Mode::Imm(Expr::Num(0x20)), .. } if *mnem == m);
    for (start, end) in small_loops(lines) {
        let body = start + 1..end;
        let seps: Vec<usize> = body.clone().filter(|&k| is(&lines[k], "sep")).collect();
        let reps: Vec<usize> = body.clone().filter(|&k| is(&lines[k], "rep")).collect();
        if let ([sep], [rep], false) = (&seps[..], &reps[..], narrow[start]) {
            let index_only = |k: usize| {
                let Line::Inst { mnem, .. } = &lines[k] else { return false };
                matches!(*mnem, "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy" | "inx" | "iny" | "dex" | "dey" | "txy" | "tyx" | "clc" | "sec" | "nop")
            };
            let mut new: Vec<Line> = vec![];
            let mut k = rep + 1;
            let mut fits = sep < rep && (start + 1..*sep).all(index_only);
            while fits && k < end {
                if index_only(k) {
                    new.push(lines[k].clone());
                    k += 1;
                    continue;
                }
                let part = |n: usize| match &lines[k + n] {
                    Line::Inst { mnem, mode, .. } => (*mnem, mode),
                    _ => ("", &Mode::Implied),
                };
                let last = k + 3;
                if last >= end {
                    fits = false;
                    break;
                }
                let by = match (part(1).0, part(2)) {
                    ("clc", ("adc", Mode::Imm(Expr::Num(n)))) => *n as u16 as i16,
                    ("sec", ("sbc", Mode::Imm(Expr::Num(n)))) => (*n as u16 as i16).wrapping_neg(),
                    _ => 0,
                };
                let one = match (part(0).0, part(3).0, by > 0) {
                    ("txa", "tax", true) => "inx",
                    ("txa", "tax", false) => "dex",
                    ("tya", "tay", true) => "iny",
                    ("tya", "tay", false) => "dey",
                    _ => "",
                };
                fits = !one.is_empty() && (1..=6).contains(&by.unsigned_abs()) && live[last] & (A | C | V) == 0;
                new.extend((0..by.unsigned_abs()).map(|_| Line::inst(one, Mode::Implied)));
                k = last + 1;
            }
            if fits {
                let narrow = |m| Line::inst(m, Mode::Imm(Expr::Num(0x20)));
                new.extend([lines[end].clone(), narrow("rep")]);
                lines.splice(*rep..=end, new);
                lines.remove(*sep);
                lines.insert(start, narrow("sep"));
                return true;
            }
        }
        // The one line that sets A, before any that reads it.
        let touch = |k: &usize| match &lines[*k] {
            Line::Inst { mnem, mode, .. } => effect(mnem, mode, narrow[*k], outside),
            _ => (ALL, ALL),
        };
        let mut uses = body.clone().filter(|k| (touch(k).0 | touch(k).1) & A != 0);
        let Some(first) = uses.next() else { continue };
        let number = matches!(&lines[first], Line::Inst { mnem: "lda", mode: Mode::Imm(_), .. });
        let same_width = narrow[start] == narrow[first];
        if number && same_width && live[first] & NZ == 0 && uses.all(|k| touch(&k).1 & A == 0) {
            let l = lines.remove(first);
            lines.insert(start, l);
            return true;
        }
    }
    false
}

/// `cmp #1 / beq a / cmp #2 / beq b`, with nobody after A, counts down:
/// `dec a / beq a / dec a / beq b`.
fn count_down(lines: &mut [Line], narrow: &[bool], live: &[Set]) {
    let labels: HashMap<String, usize> =
        lines.iter().enumerate().filter_map(|(k, l)| if let Line::Label(n) = l { Some((n.clone(), k)) } else { None }).collect();
    let test = |lines: &[Line], k: usize| match (lines.get(k), lines.get(k + 1)) {
        (Some(Line::Inst { mnem: "cmp", mode: Mode::Imm(Expr::Num(n)), .. }), Some(Line::Inst { mnem: "beq" | "bne", mode: Mode::Label(l), .. })) => {
            let to = *labels.get(l)?;
            (live[to] & (A | C) == 0 && live[k + 1] & C == 0).then_some(*n)
        }
        _ => None,
    };
    let mut k = 0;
    while k < lines.len() {
        let start = k;
        let mut chain = vec![];
        while let Some(n) = test(lines, k) {
            chain.push(n);
            k += 2;
        }
        if chain.is_empty() || live[k - 1] & A != 0 {
            k = k.max(start + 1);
            continue;
        }
        let mask = if narrow[start] { 0xff } else { 0xffff };
        // What A has gone down by.
        let mut down = 0;
        for (j, n) in chain.into_iter().enumerate() {
            let Line::Inst { mnem, mode, wide_imm, .. } = &mut lines[start + 2 * j] else { unreachable!() };
            match (n - down) & mask {
                1 => {
                    (*mnem, *mode, *wide_imm) = ("dec", Mode::Acc, false);
                    down += 1;
                }
                d if d == mask => {
                    (*mnem, *mode, *wide_imm) = ("inc", Mode::Acc, false);
                    down -= 1;
                }
                d if down != 0 => *mode = Mode::Imm(Expr::Num(d)),
                _ => {}
            }
        }
    }
}

/// `bcc a / bra b / a:` is `bcs b`.
fn branch_once(lines: &mut Vec<Line>) {
    let unnamed = unnamed(lines);
    let mut found = vec![];
    for (k, l) in lines.iter().enumerate() {
        let Line::Inst { mnem, mode: Mode::Label(a), .. } = l else { continue };
        if !is_cond_branch(mnem) {
            continue;
        }
        let bra = k + 1 + unnamed[k + 1..].iter().take_while(|q| **q).count();
        if !matches!(lines.get(bra), Some(Line::Inst { mnem: "bra", mode: Mode::Label(_), .. })) {
            continue;
        }
        if lines[bra + 1..].iter().map_while(|l| if let Line::Label(n) = l { Some(n) } else { None }).any(|n| n == a) {
            found.push((k, bra));
        }
    }
    for (k, bra) in found.into_iter().rev() {
        let Line::Inst { mode: to, .. } = lines.remove(bra) else { unreachable!() };
        let Line::Inst { mnem, mode, .. } = &mut lines[k] else { unreachable!() };
        (*mnem, *mode) = (invert_branch(mnem), to);
    }
}

/// `and #$ff / sta c / inc p / lda c / beq`: with `p` stepped first, A and the
/// flags are there already.
fn step_first(lines: &mut Vec<Line>, narrow: &[bool]) -> bool {
    let of = |l: Option<&Line>| match l {
        Some(Line::Inst { mnem, mode, .. }) => (*mnem, mode.clone()),
        _ => ("", Mode::Implied),
    };
    let mut k = 0;
    while k + 3 < lines.len() {
        let [made, kept, step, again] = [0, 1, 2, 3].map(|n| of(lines.get(k + n)));
        if let (("and" | "ora" | "eor" | "lda", Mode::Imm(_)), ("sta", Mode::Dp(c)), ("inc" | "dec", Mode::Dp(p)), ("lda", Mode::Dp(d))) =
            (&made, &kept, &step, &again)
        {
            if c == d && c.abs_diff(*p) > 1 && (k + 1..k + 4).all(|n| narrow[n] == narrow[k]) {
                lines.remove(k + 3);
                lines[k..k + 3].rotate_right(1);
                return true;
            }
        }
        k += 1;
    }
    false
}

/// `a >> 1 | b << 15` and `a << 1 | b >> 15`: the bit of `b` gets there through
/// the carry. `plain`: may be read at another time.
fn one_bit_over(lines: &mut Vec<Line>, narrow: &[bool], live: &[Set], outside: Outside, plain: &dyn Fn(&Mode) -> bool) -> bool {
    let of = |k: usize| match lines.get(k) {
        Some(Line::Inst { mnem, mode, .. }) if !narrow[k] => (*mnem, mode),
        _ => ("", &Mode::Implied),
    };
    let zero = Mode::Imm(Expr::Num(0));
    for k in 0..lines.len() {
        // The bit, alone in A: `lsr a / lda #0 / ror a / ora t`.
        let (out, over) = match (of(k).0, of(k + 2).0) {
            ("lsr", "ror") => ("lsr", "ror"),
            ("asl", "rol") => ("asl", "rol"),
            _ => continue,
        };
        if *of(k).1 != Mode::Acc || of(k + 1) != ("lda", &zero) || *of(k + 2).1 != Mode::Acc || of(k + 3).0 != "ora" {
            continue;
        }
        let t = of(k + 3).1;
        let place = match t {
            Mode::Dp(d) => dp(*d, 2),
            _ => outside.frame.words(t, 2).map_or(ALL, |w| w.0),
        };
        if live[k + 3] & (place | C) != 0 {
            continue;
        }
        let word = |mode: &Mode| Line::inst("lda", mode.clone());
        let mut new = vec![Line::inst(out, Mode::Acc)];
        // `lsr t`, or `lda a / lsr a / sta t / lda b`, before it.
        let start = if k >= 1 && of(k - 1) == (out, t) {
            new.push(word(t));
            k - 1
        } else if k >= 4 && of(k - 1).0 == "lda" && of(k - 2) == ("sta", t) && of(k - 3) == (out, &Mode::Acc) && of(k - 4).0 == "lda" {
            let (a, b) = (of(k - 4).1, of(k - 1).1);
            if !plain(a) || a == t || b == t {
                continue;
            }
            new.insert(0, word(b));
            new.push(word(a));
            k - 4
        } else {
            continue;
        };
        new.push(Line::inst(over, Mode::Acc));
        lines.splice(start..k + 4, new);
        return true;
    }
    false
}

/// `volatile`: symbols whose every access must stay as it is.
pub fn tidy(lines: &mut Vec<Line>, volatile: &HashSet<String>, outside: Outside) {
    // With a frame on the hardware stack, direct page is somewhere else.
    if lines.iter().any(|l| matches!(l, Line::Inst { mnem: "tcd", .. })) {
        return;
    }
    let plain = |m: &Mode| match m {
        Mode::Dp(_) => true,
        Mode::Abs(Expr::Sym(n, _)) | Mode::AbsX(Expr::Sym(n, _)) => !volatile.contains(n),
        _ => false,
    };
    for round in 0..16 {
        let narrow = widths(lines);
        let live = liveness(lines, &narrow, outside);
        let mut gone = vec![false; lines.len()];
        for k in 0..lines.len() {
            if gone[k] {
                continue;
            }
            let Line::Inst { mnem, mode, at, .. } = &lines[k] else { continue };
            let unused = |s: Set| live[k] & s == 0;
            let touched = outside.frame.words(mode, 2).map(|w| w.0);
            // Stores to direct page and loads whose result nothing reads.
            let dead = match (*mnem, mode) {
                ("sta" | "stx" | "sty" | "stz", Mode::Abs(_)) => touched.is_some_and(unused),
                ("lda", Mode::Abs(_)) if touched.is_some() => unused(A | NZ),
                ("ldx", Mode::Abs(_)) if touched.is_some() => unused(X | NZ),
                ("ldy", Mode::Abs(_)) if touched.is_some() => unused(Y | NZ),
                ("sta" | "stx" | "sty" | "stz", Mode::Dp(d)) => *d < 0x2f && unused(dp(*d, if narrow[k] { 1 } else { 2 })),
                ("lda", Mode::Dp(_) | Mode::Imm(_)) => unused(A | NZ),
                ("ldx", Mode::Dp(_) | Mode::Imm(_)) => unused(X | NZ),
                ("ldy", Mode::Dp(_) | Mode::Imm(_)) => unused(Y | NZ),
                ("txa" | "tya" | "and" | "ora" | "eor", Mode::Implied | Mode::Dp(_) | Mode::Imm(_)) => unused(A | NZ),
                ("inc" | "dec", Mode::Acc) => unused(A | NZ),
                ("asl" | "lsr" | "rol" | "ror", Mode::Acc) => unused(A | NZ | C),
                ("tax", _) => unused(X | NZ),
                ("tay", _) => unused(Y | NZ),
                ("clc" | "sec", _) => unused(C),
                _ => false,
            };
            if dead {
                gone[k] = true;
                continue;
            }
            // lda d / sta d
            if let (("lda", true), Some(Line::Inst { mnem: "sta", mode: to, .. })) = ((*mnem, plain(mode)), lines.get(k + 1)) {
                if mode == to && narrow[k] == narrow[k + 1] {
                    gone[k + 1] = true;
                    continue;
                }
            }
            // lda m / tax
            if let (("lda", Mode::Dp(_) | Mode::Abs(_) | Mode::Imm(_), false), Some(Line::Inst { mnem: to @ ("tax" | "tay"), .. })) =
                ((*mnem, mode, narrow[k]), lines.get(k + 1))
            {
                if live[k + 1] & A == 0 {
                    let to = if *to == "tax" { "ldx" } else { "ldy" };
                    let Line::Inst { mnem, .. } = &mut lines[k] else { unreachable!() };
                    *mnem = to;
                    gone[k + 1] = true;
                    continue;
                }
            }
            // lda m / inc a / sep / sta m, the first two in 16 bits
            if let (
                ("lda", true, false),
                Some(
                    [Line::Inst { mnem: step @ ("inc" | "dec" | "asl"), mode: Mode::Acc, .. }, Line::Inst { mnem: "sep", .. }, Line::Inst { mnem: "sta", mode: to, .. }],
                ),
            ) = ((*mnem, plain(mode), narrow[k]), lines.get(k + 1..k + 4))
            {
                if to == mode && live[k + 3] & (A | NZ) == 0 {
                    let (step, mode, at) = (*step, mode.clone(), *at);
                    lines[k + 3] = Line::Inst { mnem: step, mode, wide_imm: false, at };
                    gone[k] = true;
                    gone[k + 1] = true;
                    continue;
                }
            }
            // lda m / inc a / sta m
            if *mnem != "lda" || !plain(mode) || k + 2 >= lines.len() || narrow[k] != narrow[k + 1] || narrow[k] != narrow[k + 2] {
                continue;
            }
            let (Line::Inst { mnem: step @ ("inc" | "dec" | "asl" | "lsr"), mode: Mode::Acc, .. }, Line::Inst { mnem: "sta", mode: to, .. }) =
                (&lines[k + 1], &lines[k + 2])
            else {
                continue;
            };
            if to == mode && live[k + 2] & A == 0 {
                let (step, mode) = (*step, mode.clone());
                lines[k] = Line::Inst { mnem: step, mode, wide_imm: false, at: *at };
                gone[k + 1] = true;
                gone[k + 2] = true;
            }
        }
        loaded_again(lines, &narrow, &live, &mut gone, outside.frame);
        if !gone.contains(&true) {
            let free = |k: usize| (live[k] & NZ == 0, live[k] & V == 0);
            // (Before the next one, after which an `adc #3` may well add 4.)
            if round < 15 && settle_loops(lines, &narrow, &live, outside) {
                continue;
            }
            if round < 15 && crate::bounds::use_bounds(lines, &narrow, &free) {
                continue;
            }
            if round < 15 && narrow_before(lines, &live, volatile) {
                continue;
            }
            if round < 15 && numbers_again(lines, &narrow, &live, outside) {
                continue;
            }
            if round < 15 && one_bit_over(lines, &narrow, &live, outside, &plain) {
                continue;
            }
            if round < 15 && step_first(lines, &narrow) {
                continue;
            }
            count_down(lines, &narrow, &live);
            branch_once(lines);
            return;
        }
        let mut k = 0;
        lines.retain(|_| {
            k += 1;
            !gone[k - 1]
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(mnem: &'static str, mode: Mode) -> Line {
        Line::inst(mnem, mode)
    }

    fn num(n: i64) -> Mode {
        Mode::Imm(Expr::Num(n))
    }

    fn var(n: &str) -> Mode {
        Mode::Abs(Expr::Sym(n.into(), 0))
    }

    /// `sep / stz a / rep`, the lines, `sep / sta b / rep / rtl`, tidied, with
    /// `port` volatile.
    fn between(inner: Vec<Line>, result: Set) -> String {
        let mut lines = vec![i("sep", num(0x20)), i("stz", var("a")), i("rep", num(0x20))];
        lines.extend(inner);
        lines.extend([i("sep", num(0x20)), i("sta", var("b")), i("rep", num(0x20)), i("rtl", Mode::Implied)]);
        tidy(&mut lines, &["port".to_string()].into(), Outside { results: result, taken: &HashMap::new(), frame: &Frame::default() });
        show(&lines)
    }

    fn show(lines: &[Line]) -> String {
        let text = |l: &Line| match l {
            Line::Inst { mnem, mode: Mode::Imm(Expr::Num(n)), .. } => format!("{mnem} #{n}"),
            Line::Inst { mnem, mode: Mode::Dp(d), .. } => format!("{mnem} {d}"),
            Line::Inst { mnem, mode: Mode::Abs(Expr::Sym(n, o)), .. } => format!("{mnem} {n}+{o}"),
            Line::Inst { mnem, .. } => mnem.to_string(),
            _ => unreachable!(),
        };
        lines.iter().map(text).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn byte_work_stays_in_its_section() {
        let all = |s: &str| format!("sep #32 stz a+0 {s} sta b+0 rep #32 rtl");
        let high = |m| vec![i("lda", m), i("xba", Mode::Implied), i("and", num(1)), i("ora", Mode::Dp(6))];
        assert_eq!(between(high(Mode::Dp(8)), 0), all("lda 9 and #1 ora 6"));
        assert_eq!(between(high(var("v")), 0), all("lda v+1 and #1 ora 6"));
        // A volatile word is read whole.
        assert_eq!(between(high(var("port")), 0), all("rep #32 lda port+0 xba sep #32 and #1 ora 6"));
        // Of a shift to the right the upper byte matters, unless it is zero.
        let shift = |most| vec![i("lda", Mode::Dp(8)), i("and", num(most)), i("lsr", Mode::Acc)];
        assert_eq!(between(shift(0xf0), 0), all("lda 8 and #240 lsr"));
        assert_eq!(between(shift(0x1f0), 0), all("rep #32 lda 8 and #496 lsr sep #32"));
    }

    #[test]
    fn what_is_read_in_16_bits_later_is_made_in_16_bits() {
        let sum = || vec![i("lda", Mode::Dp(8)), i("clc", Mode::Implied), i("adc", num(0x1234))];
        assert_eq!(between(sum(), 0), "sep #32 stz a+0 lda 8 clc adc #52 sta b+0 rep #32 rtl");
        let whole = "sep #32 stz a+0 rep #32 lda 8 clc adc #4660 sep #32 sta b+0 rep #32 rtl";
        assert_eq!(between(sum(), A), whole);
        assert_eq!(between(sum(), C), whole);
    }

    #[test]
    fn a_number_that_is_there_is_not_loaded() {
        let run = |numbers: &[(&'static str, i64)], result| {
            let mut lines = vec![];
            for (k, (mnem, n)) in numbers.iter().enumerate() {
                lines.push(i(mnem, num(*n)));
                lines.push(i(if *mnem == "lda" { "sta" } else { "stx" }, var(&format!("v{k}"))));
            }
            lines.push(i("rtl", Mode::Implied));
            tidy(&mut lines, &HashSet::new(), Outside { results: result, taken: &HashMap::new(), frame: &Frame::default() });
            let text = |l: &Line| match l {
                Line::Inst { mnem, mode: Mode::Imm(Expr::Num(n)), .. } => Some(format!("{mnem} {n}")),
                Line::Inst { mnem: "sta" | "stx" | "rtl", .. } => None,
                Line::Inst { mnem, .. } => Some(mnem.to_string()),
                _ => unreachable!(),
            };
            lines.iter().filter_map(text).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(run(&[("lda", 7), ("lda", 7), ("lda", 8), ("lda", 7), ("lda", 14), ("lda", 30)], 0), "lda 7, inc, dec, asl, lda 30");
        assert_eq!(run(&[("lda", 7), ("ldx", 7), ("ldx", 8), ("lda", 8), ("lda", 0x108)], 0), "lda 7, tax, inx, inc, lda 264");
        // From 0xffff on it would be 0, which is not one more.
        assert_eq!(run(&[("lda", 0xffff), ("lda", 0), ("lda", 0)], 0), "lda 65535, lda 0");
        // Doubling sets the carry.
        assert_eq!(run(&[("lda", 7), ("lda", 14)], C), "lda 7, lda 14");
        // Somebody asks N and Z about the second one.
        assert_eq!(run(&[("lda", 7), ("lda", 7)], NZ), "lda 7, lda 7");
    }

    /// A loop, tidied.
    fn round(body: Vec<Line>) -> String {
        let mut lines = vec![i("ldx", num(0)), Line::Label("l".into())];
        lines.extend(body);
        lines.extend([i("cpx", num(0x200)), i("bcc", Mode::Label("l".into())), i("rtl", Mode::Implied)]);
        tidy(&mut lines, &HashSet::new(), Outside { results: 0, taken: &HashMap::new(), frame: &Frame::default() });
        let text = |l: &Line| match l {
            Line::Inst { mnem, mode: Mode::Imm(Expr::Num(n)), .. } => format!("{mnem} #{n}"),
            Line::Inst { mnem, .. } => mnem.to_string(),
            _ => "l:".to_string(),
        };
        lines.iter().map(text).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_loop_of_bytes_has_one_width() {
        let table = || Mode::AbsX(Expr::Sym("t".into(), 0));
        let step = |with, op, n| vec![i("txa", Mode::Implied), i(with, Mode::Implied), i(op, num(n)), i("tax", Mode::Implied)];
        let bytes = |then: Vec<Line>| [vec![i("sep", num(32)), i("lda", num(240)), i("sta", table()), i("rep", num(32))], then].concat();
        let all = |s: &str| format!("ldx #0 sep #32 lda #240 l: sta {s} cpx #512 bcc rep #32 rtl");
        assert_eq!(round(bytes(step("clc", "adc", 4))), all("inx inx inx inx"));
        assert_eq!(round(bytes(step("sec", "sbc", 2))), all("dex dex"));
        assert_eq!(round(bytes(vec![i("inx", Mode::Implied)])), all("inx"));
        // So many steps take longer than the change of the width.
        let far = round(bytes(step("clc", "adc", 7)));
        assert!(far.starts_with("ldx #0 l: sep #32 lda #240 sta rep #32 txa"), "{far}");
        // Two numbers: neither can stay.
        let two = vec![i("lda", num(1)), i("sta", table()), i("lda", num(9)), i("sta", var("v")), i("inx", Mode::Implied)];
        assert_eq!(round(two), "ldx #0 l: lda #1 sta lda #9 sta inx cpx #512 bcc rtl");
        let one = vec![i("lda", num(9)), i("sta", table()), i("inx", Mode::Implied), i("inx", Mode::Implied)];
        assert_eq!(round(one), "ldx #0 lda #9 l: sta inx inx cpx #512 bcc rtl");
        // A sum needs its number each time.
        let sum = vec![i("lda", num(9)), i("clc", Mode::Implied), i("adc", table()), i("sta", table()), i("inx", Mode::Implied)];
        assert_eq!(round(sum), "ldx #0 l: lda #9 clc adc sta inx cpx #512 bcc rtl");
    }

    #[test]
    fn words_of_the_frame_are_the_functions_own() {
        let frame = Frame { symbol: "f".into(), words: [(4, FRAME), (6, FRAME + 1)].into() };
        let at = |o| Mode::Abs(Expr::Sym("f".into(), o));
        let run = |read: Mode| {
            let mut lines =
                vec![i("sta", at(4)), i("stx", at(6)), i("stx", at(8)), i("lda", num(1)), i("sta", var("v")), i("lda", read), i("rtl", Mode::Implied)];
            tidy(&mut lines, &HashSet::new(), Outside { results: A, taken: &HashMap::new(), frame: &frame });
            show(&lines)
        };
        // (What is at 8 is no variable's.)
        assert_eq!(run(at(4)), "sta f+4 stx f+8 lda #1 sta v+0 lda f+4 rtl");
        assert_eq!(run(at(6)), "stx f+6 stx f+8 lda #1 sta v+0 lda f+6 rtl");
        // The middle of two words is both.
        assert_eq!(run(at(5)), "sta f+4 stx f+6 stx f+8 lda #1 sta v+0 lda f+5 rtl");
    }
}
