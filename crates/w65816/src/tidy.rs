//! Clean-up of a function's finished instructions, by what later ones read.
//!
//! Selection goes forward, one IR instruction at a time, and cannot know
//! whether a value it leaves in A is wanted. Here every register, flag and
//! direct-page byte has its liveness, so `lda n / inc a / sta n` can be
//! `inc n`, and what nothing reads can go.

use crate::alloc::Home;
use crate::asm::{is_cond_branch, Expr, Line, Mode};
use crate::FuncInfo;
use loomcc_ir::{Func, IrTy};
use std::collections::{HashMap, HashSet};

/// A set of registers, flags and direct-page bytes $00-$2F.
type Set = u64;
const A: Set = 1 << 48;
const X: Set = 1 << 49;
const Y: Set = 1 << 50;
const C: Set = 1 << 51;
/// N and Z.
const NZ: Set = 1 << 52;
const V: Set = 1 << 53;
const DP: Set = (1 << 48) - 1;
const ALL: Set = u64::MAX;

/// What a function's caller looks at: the result in registers and, when code
/// of 816-tcc or assembly calls it, in that compiler's words too.
pub fn results(f: &Func, abi_entry: bool) -> u64 {
    match f.ret {
        None => 0,
        Some(_) if abi_entry => A | X | Y | 0x3f,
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
pub fn taken(funcs: &HashMap<String, FuncInfo>) -> HashMap<String, u64> {
    let place = |h: &Home| match h {
        Home::Dp(d) => dp(*d, 4),
        Home::X => X,
        Home::Y => Y,
        Home::None | Home::Frame(_) => 0,
    };
    let known = funcs.values().filter(|i| i.dyn_frame.is_none());
    known.map(|i| (i.body_label.clone(), i.param_homes.iter().flatten().chain(&i.sret_home).fold(0, |s, h| s | place(h)))).collect()
}

/// What is known of the code around a function.
#[derive(Clone, Copy)]
pub struct Outside<'a> {
    /// See `results`.
    pub results: u64,
    /// See `taken`.
    pub taken: &'a HashMap<String, u64>,
}

/// What an instruction reads and what it certainly overwrites. `narrow`: A
/// has 8 bits.
fn effect(mnem: &str, mode: &Mode, narrow: bool, outside: Outside) -> (Set, Set) {
    let index = matches!(mnem, "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy");
    let width = if narrow && !index { 1 } else { 2 };
    // Reads of the address; the direct-page bytes of the operand itself.
    let (mut uses, place) = match mode {
        Mode::Dp(d) => (0, dp(*d, width)),
        Mode::DpX(_) => (X, 0),
        Mode::DpInd(d) => (dp(*d, 2), 0),
        Mode::DpIndY(d) => (dp(*d, 2) | Y, 0),
        Mode::DpIndLong(d) => (dp(*d, 3), 0),
        Mode::DpIndLongY(d) => (dp(*d, 3) | Y, 0),
        Mode::AbsX(_) | Mode::LongX(_) => (X, 0),
        Mode::AbsY(_) => (Y, 0),
        _ => (0, 0),
    };
    // An address in $0000-$00FF is direct page too, and so may be `d,x`.
    let vague = match mode {
        Mode::DpX(_) | Mode::AbsX(Expr::Num(_)) | Mode::AbsY(Expr::Num(_)) => DP,
        Mode::Abs(Expr::Num(n)) if n & 0xffff < 0x100 => DP,
        _ => 0,
    };
    // An 8-bit result leaves the upper half of A as it was.
    let to_a = if narrow { 0 } else { A };
    let load = place | vague;
    let (reads, writes) = match mnem {
        "lda" => (load, to_a | NZ),
        "ldx" => (load, X | NZ),
        "ldy" => (load, Y | NZ),
        "sta" => (A, place),
        "stx" => (X, place),
        "sty" => (Y, place),
        "stz" => (0, place),
        "and" | "ora" | "eor" => (A | load, to_a | NZ),
        "adc" | "sbc" => (A | C | load, to_a | NZ | C | V),
        "cmp" => (A | load, NZ | C),
        "cpx" => (X | load, NZ | C),
        "cpy" => (Y | load, NZ | C),
        // (With a constant only Z changes.)
        "bit" if matches!(mode, Mode::Imm(_)) => (A, 0),
        "bit" => (A | load, NZ | V),
        "inc" | "dec" if *mode == Mode::Acc => (A, to_a | NZ),
        "asl" | "lsr" if *mode == Mode::Acc => (A, to_a | NZ | C),
        "rol" | "ror" if *mode == Mode::Acc => (A | C, to_a | NZ | C),
        "inc" | "dec" => (load, place | NZ),
        "asl" | "lsr" => (load, place | NZ | C),
        "rol" | "ror" => (load | C, place | NZ | C),
        "inx" | "dex" => (X, X | NZ),
        "iny" | "dey" => (Y, Y | NZ),
        "tax" => (A, X | NZ),
        "tay" => (A, Y | NZ),
        "txa" => (X, to_a | NZ),
        "tya" => (Y, to_a | NZ),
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
        "pha" => (A, 0),
        "phx" => (X, 0),
        "phy" => (Y, 0),
        "pla" => (0, to_a | NZ),
        "plx" => (0, X | NZ),
        "ply" => (0, Y | NZ),
        "phb" | "pea" => (0, 0),
        "plb" => (0, NZ),
        "bra" | "brl" | "jmp" => (0, 0),
        "bcc" | "bcs" => (C, 0),
        "beq" | "bne" | "bmi" | "bpl" => (NZ, 0),
        "bvc" | "bvs" => (V, 0),
        "rtl" => (outside.results, 0),
        "jsl" => match mode {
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
fn next(lines: &[Line], labels: &HashMap<String, usize>, k: usize) -> Option<Vec<usize>> {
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
    let nexts: Vec<Option<Vec<usize>>> = (0..lines.len()).map(|k| next(lines, &labels, k)).collect();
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
    for _ in 0..8 {
        let narrow = widths(lines);
        let live = liveness(lines, &narrow, outside);
        let mut gone = vec![false; lines.len()];
        for k in 0..lines.len() {
            if gone[k] {
                continue;
            }
            let Line::Inst { mnem, mode, at, .. } = &lines[k] else { continue };
            let unused = |s: Set| live[k] & s == 0;
            // Stores to direct page and loads whose result nothing reads. (An
            // 8-bit load changes half of A, so it counts as if all.)
            let dead = match (*mnem, mode) {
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
            if let (("lda", Mode::Dp(d)), Some(Line::Inst { mnem: "sta", mode: Mode::Dp(to), .. })) = ((*mnem, mode), lines.get(k + 1)) {
                if d == to && narrow[k] == narrow[k + 1] {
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
        if !gone.contains(&true) {
            return;
        }
        let mut k = 0;
        lines.retain(|_| {
            k += 1;
            !gone[k - 1]
        });
    }
}
