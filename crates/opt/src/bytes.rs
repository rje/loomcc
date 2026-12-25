//! Byte variables on a machine that indexes and adds with 16 bits.
//!
//! `for (u8 i = 0; i < 64; i++) a[i] = b[i];` widens `i` at every use, and
//! each widening is an `and #$ff`. `widen_counters` keeps such a counter in a
//! 16-bit register whose high byte is always zero; that needs a mask only
//! after a step that may wrap, and a small range analysis shows that most
//! cannot. The loop is then the one a `u16` counter gives, and the 16-bit loop
//! passes apply.
//!
//! `narrow_arithmetic` goes the other way: `s = (u8)(s + x)` on bytes needs no
//! widening at all, since the high byte of the sum is dropped.

use loomcc_ir::*;
use std::collections::HashMap;

/// The values a byte register may have (inclusive); None: not reached.
type Range = Option<(i64, i64)>;
const ANY: Range = Some((0, 255));

fn join(a: Range, b: Range) -> Range {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (a, b) => a.or(b),
    }
}

fn meet(a: Range, lo: i64, hi: i64) -> Range {
    a.map(|(l, h)| (l.max(lo), h.min(hi))).filter(|(l, h)| l <= h)
}

/// `r = r + c`: c as a signed byte.
fn step(i: &Inst, r: VReg) -> Option<i64> {
    match i {
        Inst::Bin { op, dst, a: Operand::Reg(a), b: Operand::Imm(c) } if *dst == r && *a == r => match op {
            BinOp::Add => Some(*c as i8 as i64),
            BinOp::Sub => Some(-(*c as i8 as i64)),
            _ => None,
        },
        _ => None,
    }
}

fn constant(i: &Inst) -> Option<i64> {
    match i {
        Inst::Mov { src: Operand::Imm(c), .. } => Some(c & 0xff),
        _ => None,
    }
}

fn is_zext_of(i: &Inst, r: VReg) -> Option<VReg> {
    match i {
        Inst::Conv { kind: ConvKind::Zext, src: Operand::Reg(s), from: IrTy::I8, dst } if *s == r => Some(*dst),
        _ => None,
    }
}

struct Counter<'a> {
    f: &'a Func,
    r: VReg,
    /// 16-bit registers that only ever hold widened bytes.
    bytes: &'a [bool],
}

impl Counter<'_> {
    /// The range after block `bi`, and whether each step in it stays a byte.
    fn block(&self, bi: usize, mut v: Range, stays: &mut Vec<bool>) -> Range {
        for i in &self.f.blocks[bi].insts {
            if i.def() != Some(self.r) {
                continue;
            }
            v = match (step(i, self.r), constant(i), v) {
                (_, _, None) => None,
                (Some(c), _, Some((lo, hi))) => {
                    let ok = lo + c >= 0 && hi + c <= 255;
                    stays.push(ok);
                    if ok {
                        Some((lo + c, hi + c))
                    } else {
                        ANY
                    }
                }
                (_, Some(c), _) => Some((c, c)),
                _ => ANY,
            };
        }
        v
    }

    /// What the branch at the end of `bi` says about the register where it
    /// goes to `to`.
    fn refine(&self, bi: usize, to: usize, v: Range) -> Range {
        let b = &self.f.blocks[bi];
        let Term::BrCmp { cc, ty, a: Operand::Reg(x), b: with, t, f } = &b.term else { return v };
        if t == f {
            return v;
        }
        // The register itself, or its widening computed since its last change.
        let is_counter = match ty {
            IrTy::I8 => *x == self.r && (!cc.is_signed() || matches!(cc, Cond::Eq | Cond::Ne)),
            IrTy::I16 => {
                let last = |p: &dyn Fn(&Inst) -> bool| b.insts.iter().rposition(p);
                let wide = last(&|i| i.def() == Some(*x));
                wide.is_some_and(|k| is_zext_of(&b.insts[k], self.r).is_some() && last(&|i| i.def() == Some(self.r)).is_none_or(|d| d < k))
            }
            _ => false,
        };
        if !is_counter {
            return v;
        }
        let (lo, hi) = match with {
            Operand::Imm(c) if *ty == IrTy::I8 => (c & 0xff, c & 0xff),
            Operand::Imm(c) => (*c, *c),
            Operand::Reg(_) if *ty == IrTy::I8 => (0, 255),
            Operand::Reg(o) if self.bytes[o.0 as usize] => (0, 255),
            _ => return v,
        };
        // 16-bit constants out of a byte's range: leave those to folding.
        if lo < 0 || hi > 256 {
            return v;
        }
        let taken = t.0 as usize == to;
        let cc = if taken { *cc } else { cc.negate() };
        match cc {
            Cond::LtU | Cond::LtS => meet(v, 0, hi - 1),
            Cond::LeU | Cond::LeS => meet(v, 0, hi),
            Cond::GtU | Cond::GtS => meet(v, lo + 1, 255),
            Cond::GeU | Cond::GeS => meet(v, lo, 255),
            Cond::Eq => meet(v, lo, hi),
            Cond::Ne if lo == hi => match v {
                Some((l, h)) if l == lo => meet(v, l + 1, h),
                Some((l, h)) if h == hi => meet(v, l, h - 1),
                _ => v,
            },
            Cond::Ne => v,
        }
    }

    /// Whether each step, in program order, keeps the register a byte.
    fn steps_stay(&self, preds: &[Vec<BlockId>]) -> Vec<bool> {
        let n = self.f.blocks.len();
        // A parameter can be any byte; nothing else is read before it is set.
        let mut ins: Vec<Range> = vec![None; n];
        let incoming = |ins: &[Range], b: usize| {
            let mut v = if b == 0 { ANY } else { None };
            for p in &preds[b] {
                let p = p.0 as usize;
                v = join(v, self.refine(p, b, self.block(p, ins[p], &mut Vec::new())));
            }
            v
        };
        // Up to a solution. A range that keeps growing goes on to the next
        // constant that the function compares something with: `i != 100`
        // stops a counter only if its range ends there.
        let mut marks = vec![0, 255];
        for b in &self.f.blocks {
            if let Term::BrCmp { b: Operand::Imm(c), .. } = &b.term {
                marks.extend([c - 1, *c, c + 1].into_iter().filter(|c| (0..=255).contains(c)));
            }
        }
        let widened = |(lo, hi): (i64, i64)| {
            let lo = marks.iter().copied().filter(|m| *m <= lo).max().unwrap_or(0);
            (lo, marks.iter().copied().filter(|m| *m >= hi).min().unwrap_or(255))
        };
        for round in 0.. {
            let mut changed = false;
            for b in 0..n {
                let v = join(ins[b], incoming(&ins, b));
                if v != ins[b] {
                    ins[b] = if round < 3 { v } else { v.map(widened) };
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // ...then down from it: every step from a solution is one too.
        for _ in 0..3 {
            for b in 0..n {
                ins[b] = incoming(&ins, b);
            }
        }
        let mut stays = Vec::new();
        for (b, v) in ins.iter().enumerate() {
            let steps = self.f.blocks[b].insts.iter().filter(|i| step(i, self.r).is_some()).count();
            let before = stays.len();
            self.block(b, *v, &mut stays);
            // A block that is never reached proves nothing.
            stays.resize(before + steps, false);
        }
        stays
    }
}

/// Is there a path from the start to a use of `r` that does not set it?
fn may_be_unset(f: &Func, r: VReg) -> bool {
    let mut seen = vec![false; f.blocks.len()];
    let mut todo = vec![0];
    while let Some(b) = todo.pop() {
        if std::mem::replace(&mut seen[b], true) {
            continue;
        }
        let first = f.blocks[b].insts.iter().find(|i| i.uses().contains(&r) || i.def() == Some(r));
        match first {
            Some(i) if i.uses().contains(&r) => return true,
            Some(_) => {}
            None if f.blocks[b].term.uses().contains(&r) => return true,
            None => todo.extend(f.blocks[b].term.succs().iter().map(|s| s.0 as usize)),
        }
    }
    false
}

/// Keeps byte counters in clean 16-bit registers.
pub fn widen_counters(f: &mut Func) -> bool {
    let n = f.vregs.len();
    let (mut defs, mut steps) = (vec![0u32; n], vec![0u32; n]);
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        if let Some(d) = i.def() {
            defs[d.0 as usize] += 1;
            steps[d.0 as usize] += step(i, d).is_some() as u32;
        }
    }
    let params: Vec<VReg> = f.param_regs.iter().flatten().copied().collect();
    let candidates: Vec<VReg> = (0..n as u32)
        .map(VReg)
        .filter(|r| f.ty(*r) == IrTy::I8 && steps[r.0 as usize] > 0 && defs[r.0 as usize] + params.contains(r) as u32 > steps[r.0 as usize])
        .collect();
    if candidates.is_empty() {
        return false;
    }
    // While the widenings show that these compares are of small values.
    crate::range::unsign_compares(f);
    let loops = crate::licm::find_loops(f);
    let in_loop = |b: usize| loops.iter().any(|l| l.body.contains(&b));
    let bytes = crate::range::bytes(f);
    let preds = f.preds();
    let mut changed = false;
    for r in candidates {
        // Only worth it for a counter: stepped and widened in a loop.
        let (mut widened, mut stepped, mut other) = (0, 0, 0);
        for b in f.blocks.iter().enumerate().filter(|(bi, _)| in_loop(*bi)).map(|(_, b)| b) {
            for i in &b.insts {
                if is_zext_of(i, r).is_some() {
                    widened += 1;
                } else if step(i, r).is_some() {
                    stepped += 1;
                } else if i.uses().contains(&r) {
                    other += 1;
                }
            }
            other += b.term.uses().contains(&r) as usize;
        }
        if stepped == 0 || widened == 0 {
            continue;
        }
        // The widening of a parameter goes at the start of the function, which
        // must then run once; any other counter must have a value when read (the
        // high byte of an unset register is not zero).
        let unusable = if params.contains(&r) { !preds[0].is_empty() } else { may_be_unset(f, r) };
        if unusable {
            continue;
        }
        let stays = Counter { f, r, bytes: &bytes }.steps_stay(&preds);
        let masks = stays.iter().filter(|s| !**s).count();
        if masks + other >= widened + (masks == 0) as usize {
            continue;
        }
        rewrite(f, r, &stays);
        changed = true;
    }
    changed
}

/// Replaces the byte register `r` by a 16-bit one that holds its widening.
fn rewrite(f: &mut Func, r: VReg, stays: &[bool]) {
    let w = f.new_vreg(IrTy::I16);
    // A byte plus a byte does not overflow it (see range.rs).
    f.signed[w.0 as usize] = true;
    let is_param = f.param_regs.contains(&Some(r));
    let mut stays = stays.iter();
    for bi in 0..f.blocks.len() {
        let old = std::mem::take(&mut f.blocks[bi].insts);
        let mut insts = Vec::with_capacity(old.len());
        let widen = |from: VReg| Inst::Conv { kind: ConvKind::Zext, dst: w, src: Operand::Reg(from), from: IrTy::I8 };
        if bi == 0 && is_param {
            insts.push(widen(r));
        }
        let narrow = |insts: &mut Vec<Inst>, f: &mut Func| {
            let t = f.new_vreg(IrTy::I8);
            insts.push(Inst::Conv { kind: ConvKind::Trunc, dst: t, src: Operand::Reg(w), from: IrTy::I16 });
            t
        };
        for mut i in old {
            if let Some(d) = is_zext_of(&i, r) {
                insts.push(match f.ty(d) {
                    IrTy::I16 => Inst::Mov { dst: d, src: Operand::Reg(w) },
                    _ => Inst::Conv { kind: ConvKind::Zext, dst: d, src: Operand::Reg(w), from: IrTy::I16 },
                });
            } else if let Some(c) = step(&i, r) {
                let op = if c < 0 { BinOp::Sub } else { BinOp::Add };
                insts.push(Inst::Bin { op, dst: w, a: Operand::Reg(w), b: Operand::Imm(c.abs()) });
                if !stays.next().unwrap() {
                    insts.push(Inst::Bin { op: BinOp::And, dst: w, a: Operand::Reg(w), b: Operand::Imm(0xff) });
                }
            } else if let (Some(c), true) = (constant(&i), i.def() == Some(r)) {
                insts.push(Inst::Mov { dst: w, src: Operand::Imm(c) });
            } else {
                if i.uses().contains(&r) {
                    let t = narrow(&mut insts, f);
                    i.map_uses(&mut |u| Operand::Reg(if u == r { t } else { u }));
                }
                if i.def() == Some(r) {
                    let t = f.new_vreg(IrTy::I8);
                    crate::copy::set_def(&mut i, t);
                    insts.push(i);
                    insts.push(widen(t));
                } else {
                    insts.push(i);
                }
            }
        }
        if f.blocks[bi].term.uses().contains(&r) {
            let t = narrow(&mut insts, f);
            f.blocks[bi].term.map_uses(&mut |u| Operand::Reg(if u == r { t } else { u }));
        }
        f.blocks[bi].insts = insts;
    }
}

/// `t = zext a + zext b; d = trunc t` is `d = a + b` on bytes.
pub fn narrow_arithmetic(f: &mut Func) -> bool {
    let n = f.vregs.len();
    let (mut defs, mut uses) = (vec![0u32; n], vec![0u32; n]);
    for r in f.param_regs.iter().flatten() {
        defs[r.0 as usize] += 1;
    }
    for b in &f.blocks {
        for i in &b.insts {
            i.uses().iter().for_each(|u| uses[u.0 as usize] += 1);
            if let Some(d) = i.def() {
                defs[d.0 as usize] += 1;
            }
        }
        b.term.uses().iter().for_each(|u| uses[u.0 as usize] += 1);
    }
    let mut changed = false;
    for bi in 0..f.blocks.len() {
        // Within a block: where each register was defined last.
        let mut at: HashMap<VReg, usize> = HashMap::new();
        for k in 0..f.blocks[bi].insts.len() {
            let insts = &f.blocks[bi].insts;
            let narrowed = (|| {
                let Inst::Conv { kind: ConvKind::Trunc, dst, src: Operand::Reg(t), .. } = &insts[k] else { return None };
                if f.ty(*dst) != IrTy::I8 || defs[t.0 as usize] != 1 || uses[t.0 as usize] != 1 {
                    return None;
                }
                let sum = *at.get(t)?;
                let Inst::Bin { op: op @ (BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor), a, b, .. } = &insts[sum] else {
                    return None;
                };
                if f.ty(*t) != IrTy::I16 {
                    return None;
                }
                let mut widened = 0;
                let mut byte = |o: &Operand| match o {
                    Operand::Imm(c) => Some(Operand::Imm(c & 0xff)),
                    Operand::Reg(z) if defs[z.0 as usize] == 1 => {
                        let zk = *at.get(z)?;
                        match &insts[zk] {
                            Inst::Conv { kind: ConvKind::Zext | ConvKind::Sext, src: Operand::Reg(s), from: IrTy::I8, .. }
                                if zk < sum && at.get(s).is_none_or(|d| *d < zk) =>
                            {
                                widened += (uses[z.0 as usize] == 1) as u32;
                                Some(Operand::Reg(*s))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let (a, b) = (byte(a)?, byte(b)?);
                // Something has to go away for it.
                (widened > 0).then_some(Inst::Bin { op: *op, dst: *dst, a, b })
            })();
            if let Some(i) = narrowed {
                f.blocks[bi].insts[k] = i;
                changed = true;
            }
            if let Some(d) = f.blocks[bi].insts[k].def() {
                at.insert(d, k);
            }
        }
    }
    changed
}
