//! Counters of loops that need not count up.
//!
//! `for (i = 0; i < 12; i++) a[i].x++;` indexes with `i * size`, which the
//! loop steps by itself. What is left of `i` is its step and its test, and the
//! test can ask the other variable instead (`replace_tests`). Where there is
//! no other, `i` counts the passes that remain: a decrement sets the flags, so
//! the test costs a branch and no comparison (`count_down`).

use crate::bits::Ones;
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

/// Where each register is set, and where read (a branch has the highest number).
struct Places {
    sets: Vec<Vec<(usize, usize)>>,
    reads: Vec<Vec<(usize, usize)>>,
}

impl Places {
    fn of(f: &Func) -> Places {
        let mut p = Places { sets: vec![vec![]; f.vregs.len()], reads: vec![vec![]; f.vregs.len()] };
        for (b, block) in f.blocks.iter().enumerate() {
            let mut read = |r: VReg, at| {
                let v = &mut p.reads[r.0 as usize];
                if v.last() != Some(&at) {
                    v.push(at);
                }
            };
            for (k, i) in block.insts.iter().enumerate() {
                i.uses().into_iter().for_each(|r| read(r, (b, k)));
                if let Some(d) = i.def() {
                    p.sets[d.0 as usize].push((b, k));
                }
            }
            block.term.uses().into_iter().for_each(|r| read(r, (b, usize::MAX)));
        }
        p
    }

    /// The instructions and branches that read it, but for its own step.
    fn readers(&self, s: &Stepped) -> Vec<(usize, usize)> {
        self.reads[s.reg.0 as usize].iter().filter(|at| **at != s.at).copied().collect()
    }
}

fn stepped(f: &Func, loops: &[Loop], l: &Loop, defs: &[u32], places: &Places, idom: &[Option<usize>]) -> Vec<Stepped> {
    let mut out = vec![];
    for &b in &l.body {
        for (k, i) in f.blocks[b].insts.iter().enumerate() {
            let Inst::Bin { op: op @ (BinOp::Add | BinOp::Sub), dst, a: Operand::Reg(x), b: Operand::Imm(c) } = i else { continue };
            if dst != x || defs[dst.0 as usize] != 2 || !matches!(f.ty(*dst), IrTy::I8 | IrTy::I16) {
                continue;
            }
            // (A parameter has its other definition nowhere.)
            let Some(&start) = places.sets[dst.0 as usize].iter().find(|at| **at != (b, k)) else { continue };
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

/// A counter nothing reads but the branch after its step, which leaves the
/// loop: the condition to stay, with the counter on the left.
fn only_counts(f: &Func, places: &Places, l: &Loop, s: &Stepped) -> Option<(Cond, Operand)> {
    let b = s.at.0;
    // (What reads it on the way to the loop reads what it starts with.)
    let before = |at: &(usize, usize)| at.0 == s.start.0 && at.1 > s.start.1;
    if places.readers(s).into_iter().filter(|at| !before(at)).ne([(b, usize::MAX)]) {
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

/// What is known of a counter that starts with a constant and that a test
/// right after the step keeps in bounds.
pub struct Bound {
    pub reg: VReg,
    /// The most it ever holds, and what it holds in the loop until its step.
    pub most: u64,
    pub inside: u64,
    /// The least that it holds in the loop until its step.
    pub least: u64,
    /// It is tested against this register, unsigned or signed, and steps by
    /// that much: `most` and `inside` are what it starts with (see `limited`).
    pub limit: Option<(VReg, bool, i64)>,
    pub step: (usize, usize),
    pub body: std::collections::BTreeSet<usize>,
}

impl Bound {
    /// `most` and `inside` if what it is tested against is no more than `limit`.
    pub fn limited(&self, limit: u64, mask: u64) -> (u64, u64) {
        let Some((_, signed, by)) = self.limit else { return (self.most, self.inside) };
        let most = (limit + by as u64).saturating_sub(1);
        if most > if signed { mask >> 1 } else { mask } {
            return (mask, mask);
        }
        (most.max(self.most), limit.saturating_sub(1).max(self.inside))
    }
}

pub fn bounds(f: &Func) -> Vec<Bound> {
    let tested = |b: &Block| {
        matches!(&b.term, Term::BrCmp { a: Operand::Reg(_), b: Operand::Imm(_) | Operand::Reg(_), .. })
            && b.insts.iter().any(|i| matches!(i, Inst::Bin { op: BinOp::Add | BinOp::Sub, dst, a: Operand::Reg(x), b: Operand::Imm(_) } if dst == x))
    };
    if !f.blocks.iter().any(tested) {
        return vec![];
    }
    let (loops, idom, defs, places) = (find_loops(f), dominators(f), def_counts(f), Places::of(f));
    let mut out = vec![];
    for l in &loops {
        for s in stepped(f, &loops, l, &defs, &places, &idom) {
            let Inst::Mov { src: Operand::Imm(first), .. } = &f.blocks[s.start.0].insts[s.start.1] else { continue };
            let Term::BrCmp { cc, ty: t, a: Operand::Reg(r), b: with, t: yes, f: no } = &f.blocks[s.at.0].term else { continue };
            let (stays, leaves) = (l.body.contains(&(yes.0 as usize)), l.body.contains(&(no.0 as usize)));
            // (Its lower byte will do for one that never needs more.)
            let ty = *t;
            let low = |i: &Inst| matches!(i, Inst::Conv { kind: ConvKind::Trunc, dst, src: Operand::Reg(x), .. } if dst == r && *x == s.reg);
            let byte = || ty == IrTy::I8 && defs[r.0 as usize] == 1 && f.blocks[s.at.0].insts[s.at.1..].iter().any(low) && (0..0x100).contains(first);
            if stays == leaves || if *r == s.reg { ty != f.ty(s.reg) } else { !byte() } {
                continue;
            }
            let cc = if stays { *cc } else { cc.negate() };
            let (first, by) = (ty.zext(*first), ty.sext(s.by));
            let half = ty.mask() as i64 >> 1;
            let k = match with {
                Operand::Imm(k) => ty.zext(*k),
                Operand::Reg(n) if *n != s.reg && *r == s.reg && by > 0 && (cc == Cond::LtU || cc == Cond::LtS && first <= half) => {
                    let (most, limit) = (first as u64, Some((*n, cc == Cond::LtS, by)));
                    out.push(Bound { reg: s.reg, most, inside: most, least: if by == 1 { most } else { 0 }, limit, step: s.at, body: l.body.clone() });
                    continue;
                }
                _ => continue,
            };
            let (most, inside) = match cc {
                Cond::LtU if by > 0 && k > 0 => (k - 1 + by, k - 1),
                Cond::LtS if by > 0 && k > 0 && first <= half && k <= half && k - 1 + by <= half => (k - 1 + by, k - 1),
                Cond::Ne if by > 0 && k > first && (k - first) % by == 0 => (k, k - by),
                Cond::Ne if by < 0 && k < first && (first - k) % by == 0 => (first, first),
                Cond::GtU if by < 0 && k >= -by - 1 => (first, first),
                _ => continue,
            };
            if (0..=ty.mask() as i64).contains(&most.max(first)) {
                let (most, inside) = (most.max(first) as u64, inside.max(first) as u64);
                let least = if by > 0 { first } else { first.min(if cc == Cond::Ne { k - by } else { k + 1 }) } as u64;
                out.push(Bound { reg: s.reg, most, inside, least, limit: None, step: s.at, body: l.body.clone() });
            }
        }
    }
    out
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

pub fn simplify_counters(f: &mut Func) -> bool {
    // (No block or branch comes or goes.)
    let (loops, idom) = (find_loops(f), dominators(f));
    let (mut defs, mut places) = (def_counts(f), Places::of(f));
    let mut did = false;
    for l in &loops {
        while one(f, &loops, l, &defs, &places, &idom) {
            (defs, places) = (def_counts(f), Places::of(f));
            did = true;
        }
    }
    did
}

fn one(f: &mut Func, loops: &[Loop], l: &Loop, defs: &[u32], places: &Places, idom: &[Option<usize>]) -> bool {
    let vars = stepped(f, loops, l, defs, places, idom);
    let begins = |s: &Stepped| match &f.blocks[s.start.0].insts[s.start.1] {
        Inst::Mov { src: Operand::Imm(v), .. } => Some(*v),
        _ => None,
    };
    for i in &vars {
        let Some((cc, with)) = only_counts(f, places, l, i) else { continue };
        if let Some((j, scale, limit)) = multiple(f, places, l, &vars, i, cc, &with) {
            test_multiple(f, l, i, j, scale, limit);
            return true;
        }
        if places.readers(i).len() != 1 {
            continue;
        }
        let (Some(first), Operand::Imm(with)) = (begins(i), &with) else { continue };
        let Some(n) = passes(f.ty(i.reg), first, i.by, cc, *with) else { continue };
        // Another variable that is somewhere new on each of these passes.
        let other = vars.iter().find_map(|j| {
            let from = begins(j)?;
            let fits = j.reg != i.reg && f.ty(j.reg) == IrTy::I16 && j.at.0 == i.at.0 && j.by != 0 && (j.by * n).abs() < 0x10000;
            (fits && !places.readers(j).is_empty()).then(|| (j.reg, IrTy::I16.zext(from + j.by * n)))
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
        // (Last, for the branch to have its flags.)
        f.blocks[i.at.0].insts.remove(i.at.1);
        f.blocks[i.at.0].insts.push(Inst::Bin { op: BinOp::Sub, dst: left, a: Operand::Reg(left), b: Operand::Imm(1) });
        stay(f, l, i.at.0, left, 0);
        return true;
    }
    false
}

/// `if (i != j)` for counters of which each has a variable that is always
/// `scale * i`, one scale for both: those can be compared instead, and with
/// nothing else to do for them the counters go.
pub fn compare_multiples(f: &mut Func) -> bool {
    let equality = |i: &Inst| matches!(i, Inst::Cmp { cc: Cond::Eq | Cond::Ne, .. });
    let asks = |b: &Block| b.insts.iter().any(equality) || matches!(b.term, Term::BrCmp { cc: Cond::Eq | Cond::Ne, .. });
    if !f.blocks.iter().any(asks) {
        return false;
    }
    let (loops, idom, defs, places) = (find_loops(f), dominators(f), def_counts(f), Places::of(f));
    struct Pair {
        i: VReg,
        multiple: VReg,
        scale: i64,
        /// The most the counter holds, the block of both steps and the places
        /// between them.
        most: i64,
        steps: (usize, std::ops::Range<usize>),
        body: std::collections::BTreeSet<usize>,
        readers: Vec<(usize, usize)>,
    }
    let bounds: Vec<Bound> = bounds(f).into_iter().filter(|b| b.limit.is_none()).collect();
    let mut pairs: Vec<Pair> = vec![];
    for l in &loops {
        let vars = stepped(f, &loops, l, &defs, &places, &idom);
        let first = |s: &Stepped| match &f.blocks[s.start.0].insts[s.start.1] {
            Inst::Mov { src: Operand::Imm(v), .. } => Some(f.ty(s.reg).zext(*v)),
            _ => None,
        };
        for i in &vars {
            let Some(bound) = bounds.iter().find(|b| b.reg == i.reg && b.step == i.at) else { continue };
            let (Some(from), by) = (first(i), f.ty(i.reg).sext(i.by)) else { continue };
            for m in vars.iter().filter(|m| m.reg != i.reg && f.ty(m.reg) == IrTy::I16 && m.at.0 == i.at.0) {
                let step = IrTy::I16.sext(m.by);
                let scale = step / by;
                let most = bound.most as i64;
                if scale < 1 || scale * by != step || first(m) != Some(from * scale) || most * scale > 0xffff {
                    continue;
                }
                // (The test that ends the loop is asked of the other as well.)
                let readers = places.readers(i).into_iter().filter(|at| *at != (i.at.0, usize::MAX) && *at != i.start).collect();
                let steps = (i.at.0, i.at.1.min(m.at.1)..i.at.1.max(m.at.1) + 1);
                pairs.push(Pair { i: i.reg, multiple: m.reg, scale, most, steps, body: l.body.clone(), readers });
            }
        }
    }
    let sides = |at: (usize, usize)| -> Option<(Operand, Operand)> {
        let b = &f.blocks[at.0];
        match (b.insts.get(at.1), &b.term) {
            (Some(Inst::Cmp { cc: Cond::Eq | Cond::Ne, a, b, .. }), _) => Some((a.clone(), b.clone())),
            (None, Term::BrCmp { cc: Cond::Eq | Cond::Ne, a, b, .. }) => Some((a.clone(), b.clone())),
            _ => None,
        }
    };
    // What a comparison can ask instead, given which pairs there are.
    let instead = |at: (usize, usize), pairs: &[Pair], scale: i64| -> Option<(Operand, Operand)> {
        let (a, b) = sides(at)?;
        let other = |o: &Operand| match o {
            Operand::Reg(r) => pairs
                .iter()
                .find(|p| p.i == *r && p.scale == scale && p.body.contains(&at.0) && !(at.0 == p.steps.0 && p.steps.1.contains(&at.1)))
                .map(|p| (Operand::Reg(p.multiple), p.most)),
            Operand::Imm(v) if (0..=0xffff).contains(&(v * scale)) => Some((Operand::Imm(v * scale), 0)),
            _ => None,
        };
        let (a, b) = (other(&a)?, other(&b)?);
        (a.0.imm().is_none() || b.0.imm().is_none()).then_some((a.0, b.0))
    };
    loop {
        let before = pairs.len();
        let keep: Vec<bool> = pairs.iter().map(|p| p.readers.iter().all(|&at| instead(at, &pairs, p.scale).is_some())).collect();
        let mut k = keep.into_iter();
        pairs.retain(|_| k.next().unwrap());
        if pairs.len() == before {
            break;
        }
    }
    let mut new = vec![];
    for (n, p) in pairs.iter().enumerate() {
        for &at in &p.readers {
            // (Of several scales the first.)
            if pairs[..n].iter().all(|q| q.i != p.i || q.scale == p.scale) {
                new.extend(instead(at, &pairs, p.scale).map(|n| (at, n)));
            }
        }
    }
    let changed = !new.is_empty();
    for (at, (x, y)) in new {
        let block = &mut f.blocks[at.0];
        let is = |ty: &mut IrTy, a: &mut Operand, b: &mut Operand| (*ty, *a, *b) = (IrTy::I16, x, y);
        match (block.insts.get_mut(at.1), &mut block.term) {
            (Some(Inst::Cmp { ty, a, b, .. }), _) | (None, Term::BrCmp { ty, a, b, .. }) => is(ty, a, b),
            _ => unreachable!(),
        }
    }
    changed
}

/// Another variable that is always `scale * i`, for a counter `i` that starts
/// or ends at a variable: `scale * i < scale * limit` is the same question if
/// neither product can be too large.
fn multiple(f: &Func, places: &Places, l: &Loop, vars: &[Stepped], i: &Stepped, cc: Cond, limit: &Operand) -> Option<(VReg, i64, Operand)> {
    if f.ty(i.reg) != IrTy::I16 || i.by <= 0 || !matches!(cc, Cond::LtU | Cond::LtS) {
        return None;
    }
    let ones = Ones::of(f);
    let start = &f.blocks[i.start.0].insts[i.start.1];
    let first = match start {
        Inst::Mov { src: Operand::Imm(v), .. } => Some(IrTy::I16.zext(*v)),
        _ => None,
    };
    if let (Some(_), Operand::Imm(_)) = (first, limit) {
        return None; // (`passes` knows more.)
    }
    let most_end = match limit {
        Operand::Imm(v) => IrTy::I16.zext(*v),
        Operand::Reg(r) => {
            // The same in all passes, and known where the loop is entered.
            let sets = &places.sets[r.0 as usize];
            if f.ty(*r) != IrTy::I16 || sets.iter().any(|at| l.body.contains(&at.0)) || sets.len() > 1 {
                return None;
            }
            ones.operand(limit, IrTy::I16) as i64
        }
        _ => return None,
    };
    // A test on the way in, or what its bits say.
    let guarded = (0..f.blocks.len()).filter(|b| !l.body.contains(b)).all(|b| {
        let term = &f.blocks[b].term;
        let enters = |to: &BlockId| to.0 as usize == l.header;
        match term {
            Term::BrCmp { cc: Cond::LtU, a: Operand::Reg(r), b: k, t, f: no, .. } if enters(t) => !enters(no) && *r == i.reg && k == limit,
            _ => !term.succs().iter().any(enters),
        }
    });
    let most_start = first.unwrap_or(ones.result(f, start, IrTy::I16, i.start) as i64);
    let most = i.by + if guarded { most_end } else { most_end.max(most_start) };
    if cc == Cond::LtS && most > 0x7fff {
        return None;
    }
    vars.iter().find_map(|j| {
        let scale = j.by / i.by;
        let same_place = j.reg != i.reg && f.ty(j.reg) == IrTy::I16 && j.at.0 == i.at.0 && j.by == scale * i.by;
        let simple = scale.count_ones() == 1 || matches!(limit, Operand::Imm(_));
        if !same_place || scale < 1 || !simple || scale * most > 0xffff || places.readers(j).is_empty() {
            return None;
        }
        let begins = match (&f.blocks[j.start.0].insts[j.start.1], first) {
            (Inst::Mov { src: Operand::Imm(v), .. }, Some(first)) => IrTy::I16.zext(*v) == scale * first,
            (Inst::Bin { op, a: Operand::Reg(r), b: Operand::Imm(k), .. }, _) => {
                let of_i = *r == i.reg && j.start.0 == i.start.0 && j.start.1 > i.start.1;
                of_i && matches!((op, *k), (BinOp::Mul, k) if k == scale) || of_i && *op == BinOp::Shl && *k < 16 && 1 << k == scale
            }
            _ => false,
        };
        begins.then(|| (j.reg, scale, limit.clone()))
    })
}

fn test_multiple(f: &mut Func, l: &Loop, i: &Stepped, j: VReg, scale: i64, limit: Operand) {
    let end = match limit {
        Operand::Imm(v) => Operand::Imm(IrTy::I16.zext(v) * scale),
        limit => {
            // Where it is set, or, for a parameter, first of all.
            let end = f.new_vreg(IrTy::I16);
            let sets = |b: &Block| b.insts.iter().position(|i| i.def().is_some_and(|d| limit == Operand::Reg(d)));
            let (at, k) = f.blocks.iter().enumerate().find_map(|(b, block)| Some((b, sets(block)? + 1))).unwrap_or((0, 0));
            f.blocks[at].insts.insert(k, Inst::Bin { op: BinOp::Mul, dst: end, a: limit, b: Operand::Imm(scale) });
            Operand::Reg(end)
        }
    };
    let b = i.at.0;
    f.blocks[b].insts.retain(|x| !matches!(x, Inst::Bin { dst, a: Operand::Reg(r), .. } if *dst == i.reg && dst == r));
    if let Term::BrCmp { t, f: e, .. } = &f.blocks[b].term {
        let (t, e) = if l.body.contains(&(t.0 as usize)) { (*t, *e) } else { (*e, *t) };
        f.blocks[b].term = Term::BrCmp { cc: Cond::LtU, ty: IrTy::I16, a: Operand::Reg(j), b: end, t, f: e };
    }
}

/// `for (i = 0; i < 64; i++) a[i] = b[i];` with bytes goes two at a time: a
/// word costs one clock cycle more than a byte, and saves the change to 8
/// bits. Only loops of nothing else, of an even number of passes, between
/// places that are known to be apart.
pub fn bytes_by_words(f: &mut Func) -> bool {
    let (loops, idom, defs) = (find_loops(f), dominators(f), def_counts(f));
    let mut did = false;
    for l in loops.iter().filter(|l| l.body.len() == 1) {
        let b = l.header;
        let Term::BrCmp { cc, ty, a: Operand::Reg(r), b: Operand::Imm(with), t, .. } = &f.blocks[b].term else { continue };
        let (r, cc, with, ty) = (*r, if t.0 as usize == b { *cc } else { cc.negate() }, *with, *ty);
        let bytes = |i: &Inst| match i {
            Inst::Load { dst, volatile, .. } => !volatile && f.ty(*dst) == IrTy::I8 && defs[dst.0 as usize] == 1,
            Inst::Store { ty, volatile, .. } => !volatile && *ty == IrTy::I8,
            _ => matches!(i, Inst::Bin { op: BinOp::Add | BinOp::Sub, dst, a: Operand::Reg(x), b: Operand::Imm(_) } if x == dst),
        };
        if !f.blocks[b].insts.iter().all(bytes) {
            continue;
        }
        let places = Places::of(f);
        let steps = stepped(f, &loops, l, &defs, &places, &idom);
        let Some(count) = steps.iter().find(|s| s.reg == r && f.ty(r) == ty) else { continue };
        let Inst::Mov { src: Operand::Imm(first), .. } = &f.blocks[count.start.0].insts[count.start.1] else { continue };
        let Some(n) = passes(ty, *first, count.by, cc, with).filter(|n| n % 2 == 0 && *n >= 4) else { continue };
        let end = ty.zext(first + n * count.by);
        // Each step goes one on, and comes after the accesses.
        let block = &f.blocks[b];
        let mut step_of: Vec<(VReg, i64)> = vec![];
        let (mut reads, mut writes): (Vec<&Addr>, Vec<&Addr>) = (vec![], vec![]);
        let mut loaded: Vec<VReg> = vec![];
        let mut kept: Vec<VReg> = vec![];
        let mut fits = true;
        for i in &block.insts {
            match i {
                Inst::Bin { op, dst, b: Operand::Imm(c), .. } => step_of.push((*dst, f.ty(*dst).sext(if *op == BinOp::Add { *c } else { -*c }))),
                Inst::Load { dst, addr, .. } => {
                    loaded.push(*dst);
                    reads.push(addr);
                }
                Inst::Store { addr, src, .. } => {
                    match src {
                        Operand::Imm(_) => {}
                        Operand::Reg(v) if loaded.contains(v) => {}
                        Operand::Reg(v) if !block.insts.iter().any(|x| x.def() == Some(*v)) && f.ty(*v) == IrTy::I8 => kept.push(*v),
                        _ => fits = false,
                    }
                    writes.push(addr);
                }
                _ => fits = false,
            }
            fits &= i.addrs().is_empty() || step_of.is_empty();
        }
        // What moves the place of an access has to move it by one byte.
        let moves = |a: &Addr| {
            let by = |r: VReg| step_of.iter().find(|s| s.0 == r).map_or(0, |s| s.1);
            let base = if let Base::Reg(p) = &a.base { by(*p) } else { 0 };
            base + a.index.map_or(0, |(i, s)| by(i) * s as i64)
        };
        let apart = |a: &Addr, b: &Addr| a == b || matches!((&a.base, &b.base), (Base::Global(x), Base::Global(y)) if x != y);
        fits &= !writes.is_empty() && reads.iter().chain(&writes).all(|a| moves(a) == 1);
        fits &= writes.iter().enumerate().all(|(k, w)| reads.iter().all(|r| apart(w, r)) && writes[..k].iter().all(|v| apart(w, v)));
        fits &= loaded.iter().all(|v| places.reads[v.0 as usize].iter().all(|at| at.0 == b && at.1 != usize::MAX));
        // Each steps once in a pass.
        fits &= step_of.iter().enumerate().all(|(k, s)| step_of[..k].iter().all(|o| o.0 != s.0));
        if !fits || !kept.is_empty() && n < 8 {
            continue;
        }
        let Some(ph) = crate::licm::preheader(f, l) else { continue };
        let mut new: Vec<(VReg, VReg)> = loaded.iter().map(|v| (*v, f.new_vreg(IrTy::I16))).collect();
        kept.sort();
        kept.dedup();
        for v in kept {
            // The byte in both halves.
            let (z, s, w) = (f.new_vreg(IrTy::I16), f.new_vreg(IrTy::I16), f.new_vreg(IrTy::I16));
            let whole = Operand::Reg(z);
            f.blocks[ph].insts.extend([
                Inst::Conv { kind: ConvKind::Zext, dst: z, src: Operand::Reg(v), from: IrTy::I8 },
                Inst::Bin { op: BinOp::Shl, dst: s, a: whole.clone(), b: Operand::Imm(8) },
                Inst::Bin { op: BinOp::Or, dst: w, a: Operand::Reg(s), b: whole },
            ]);
            new.push((v, w));
        }
        let to = |v: VReg| new.iter().find(|x| x.0 == v).unwrap().1;
        for i in &mut f.blocks[b].insts {
            match i {
                Inst::Bin { b: Operand::Imm(c), .. } => *c *= 2,
                Inst::Load { dst, .. } => *dst = to(*dst),
                Inst::Store { src, ty, .. } => {
                    *ty = IrTy::I16;
                    match src {
                        Operand::Imm(v) => *v = (*v & 0xff) * 0x101,
                        Operand::Reg(v) => *v = to(*v),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if let Term::BrCmp { t, f: e, .. } = &f.blocks[b].term {
            let out = if t.0 as usize == b { *e } else { *t };
            f.blocks[b].term = Term::BrCmp { cc: Cond::Ne, ty, a: Operand::Reg(r), b: Operand::Imm(end), t: BlockId(b as u32), f: out };
        }
        did = true;
    }
    did
}
