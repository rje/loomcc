//! Counters of loops that need not count up.
//!
//! `for (i = 0; i < 12; i++) a[i].x++;` indexes with `i * size`, which the
//! loop steps by itself. What is left of `i` is its step and its test, and the
//! test can ask the other variable instead (`replace_tests`). Where there is
//! no other, `i` counts the passes that remain: a decrement sets the flags, so
//! the test costs a branch and no comparison (`count_down`).

use crate::copy::{def_counts, dominates, dominators};
use crate::licm::{find_loops, Loop};
use loomcc_ir::*;

/// A variable a loop changes in one place, by a constant.
struct Stepped {
    reg: VReg,
    by: i64,
    /// Its step.
    at: (usize, usize),
    /// Where it gets the value it has when the loop is entered.
    start: (usize, usize),
}

fn stepped(f: &Func, loops: &[Loop], l: &Loop, defs: &[u32], idom: &[Option<usize>]) -> Vec<Stepped> {
    let mut out = vec![];
    for &b in &l.body {
        for (k, i) in f.blocks[b].insts.iter().enumerate() {
            let Inst::Bin { op: op @ (BinOp::Add | BinOp::Sub), dst, a: Operand::Reg(x), b: Operand::Imm(c) } = i else { continue };
            if dst != x || defs[dst.0 as usize] != 2 || !matches!(f.ty(*dst), IrTy::I8 | IrTy::I16) {
                continue;
            }
            let sets = |&(sb, sk): &(usize, usize)| (sb, sk) != (b, k) && f.blocks[sb].insts[sk].def() == Some(*dst);
            let all = (0..f.blocks.len()).flat_map(|sb| (0..f.blocks[sb].insts.len()).map(move |sk| (sb, sk)));
            // (A parameter has its other definition nowhere.)
            let Some(start) = { all }.find(sets) else { continue };
            // Run again whenever the loop is entered again.
            let fresh = loops.iter().all(|o| !o.body.contains(&l.header) || o.header == l.header || o.body.contains(&start.0));
            if fresh && !l.body.contains(&start.0) && dominates(idom, start.0, l.header) {
                let by = if *op == BinOp::Add { *c } else { -*c };
                out.push(Stepped { reg: *dst, by, at: (b, k), start });
            }
        }
    }
    out
}

/// The instructions and branches that read `r`, but for its own step.
fn readers(f: &Func, s: &Stepped) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for (b, block) in f.blocks.iter().enumerate() {
        let insts = block.insts.iter().enumerate().filter(|(k, i)| (b, *k) != s.at && i.uses().contains(&s.reg));
        out.extend(insts.map(|(k, _)| (b, k)));
        if block.term.uses().contains(&s.reg) {
            out.push((b, usize::MAX));
        }
    }
    out
}

/// A counter nothing reads but the branch after its step, which leaves the
/// loop: the condition to stay, with the counter on the left.
fn only_counts(f: &Func, l: &Loop, s: &Stepped) -> Option<(Cond, Operand)> {
    let b = s.at.0;
    if readers(f, s) != [(b, usize::MAX)] {
        return None;
    }
    let Term::BrCmp { cc, ty, a, b: with, t, f: e } = &f.blocks[b].term else { return None };
    if *ty != f.ty(s.reg) {
        return None;
    }
    let (cc, with) = match (a, with) {
        (Operand::Reg(r), o) if *r == s.reg && *o != Operand::Reg(s.reg) => (*cc, o),
        (o, Operand::Reg(r)) if *r == s.reg && *o != Operand::Reg(s.reg) => (cc.swap(), o),
        _ => return None,
    };
    match (l.body.contains(&(t.0 as usize)), l.body.contains(&(e.0 as usize))) {
        (true, false) => Some((cc, with.clone())),
        (false, true) => Some((cc.negate(), with.clone())),
        _ => None,
    }
}

/// How often the step runs before its test leaves the loop, if it does.
fn passes(ty: IrTy, start: i64, by: i64, cc: Cond, with: i64) -> Option<i64> {
    let mut v = start;
    (1..=1i64 << ty.bits()).find(|_| {
        v = ty.zext(v.wrapping_add(by));
        !cc.eval(ty, v, ty.zext(with))
    })
}

fn stay(f: &mut Func, l: &Loop, b: usize, a: VReg, with: i64) {
    if let Term::BrCmp { t, f: e, .. } = &f.blocks[b].term {
        let (t, e) = if l.body.contains(&(t.0 as usize)) { (*t, *e) } else { (*e, *t) };
        f.blocks[b].term = Term::BrCmp { cc: Cond::Ne, ty: IrTy::I16, a: Operand::Reg(a), b: Operand::Imm(with), t, f: e };
    }
}

fn one(f: &mut Func) -> bool {
    let (loops, defs, idom) = (find_loops(f), def_counts(f), dominators(f));
    for l in &loops {
        let vars = stepped(f, &loops, l, &defs, &idom);
        let begins = |s: &Stepped| match &f.blocks[s.start.0].insts[s.start.1] {
            Inst::Mov { src: Operand::Imm(v), .. } => Some(*v),
            _ => None,
        };
        for i in &vars {
            let Some((cc, with)) = only_counts(f, l, i) else { continue };
            let (Some(first), Operand::Imm(with)) = (begins(i), &with) else { continue };
            let Some(n) = passes(f.ty(i.reg), first, i.by, cc, *with) else { continue };
            // Another variable that is somewhere new on each of these passes.
            let other = vars.iter().find_map(|j| {
                let from = begins(j)?;
                let fits = j.reg != i.reg && f.ty(j.reg) == IrTy::I16 && j.at.0 == i.at.0 && j.by != 0 && (j.by * n).abs() < 0x10000;
                (fits && !readers(f, j).is_empty()).then(|| (j.reg, IrTy::I16.zext(from + j.by * n)))
            });
            if let Some((j, end)) = other {
                stay(f, l, i.at.0, j, end);
                // (The later one of the two first, should they share a block.)
                let mut gone = [i.at, i.start];
                gone.sort_by_key(|g| std::cmp::Reverse(g.1));
                for (b, k) in gone {
                    f.blocks[b].insts.remove(k);
                }
                return true;
            }
            if i.by == -1 && (cc, *with) == (Cond::Ne, 0) || n > 0xffff {
                continue;
            }
            let left = f.new_vreg(IrTy::I16);
            f.blocks[i.start.0].insts[i.start.1] = Inst::Mov { dst: left, src: Operand::Imm(n) };
            f.blocks[i.at.0].insts[i.at.1] = Inst::Bin { op: BinOp::Sub, dst: left, a: Operand::Reg(left), b: Operand::Imm(1) };
            stay(f, l, i.at.0, left, 0);
            return true;
        }
    }
    false
}

pub fn simplify_counters(f: &mut Func) -> bool {
    let mut did = false;
    while one(f) {
        did = true;
    }
    did
}
