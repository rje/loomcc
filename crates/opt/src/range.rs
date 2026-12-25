//! Non-negativity analysis and re-folding of signed indexes.
//!
//! Lowering computes `p + i*s` with 16-bit arithmetic (a `lea`) when `i` is
//! signed, because the 65816's indexed modes carry into the bank byte and a
//! negative index must wrap inside the bank instead. When `i` is provably
//! non-negative the two agree, and the access can index directly
//! (`[p],y`). Arithmetic on registers of a signed C type cannot overflow
//! (it would be undefined), so a sum of non-negative signed values stays
//! non-negative.

use crate::copy::{def_counts, dominates, dominators};
use crate::licm::find_loops;
use loomcc_ir::*;

/// 16-bit registers whose value is always a byte (0..0x100): widened
/// bytes, masks with a byte, and copies of them.
pub fn bytes(f: &Func) -> Vec<bool> {
    let n = f.vregs.len();
    let mut sm: Vec<bool> = (0..n).map(|i| f.vregs[i] == IrTy::I16).collect();
    for r in f.param_regs.iter().flatten() {
        sm[r.0 as usize] = false;
    }
    let op_sm = |o: &Operand, sm: &[bool]| match o {
        Operand::Imm(v) => (0..0x100).contains(v),
        Operand::Reg(r) => sm[r.0 as usize],
        _ => false,
    };
    loop {
        let mut changed = false;
        for b in &f.blocks {
            for i in &b.insts {
                let Some(d) = i.def() else { continue };
                if !sm[d.0 as usize] {
                    continue;
                }
                let ok = match i {
                    Inst::Mov { src, .. } => op_sm(src, &sm),
                    Inst::Conv { kind: ConvKind::Zext, from: IrTy::I8, .. } => true,
                    Inst::Bin { op: BinOp::And, a, b, .. } => op_sm(a, &sm) || op_sm(b, &sm),
                    Inst::Bin { op: BinOp::ShrU, a, .. } => op_sm(a, &sm),
                    _ => false,
                };
                if !ok {
                    sm[d.0 as usize] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            return sm;
        }
    }
}

/// Registers whose value is always in 0..0x8000 (as 16 bits).
pub fn nonneg(f: &Func) -> Vec<bool> {
    let sm = bytes(f);
    let n = f.vregs.len();
    let mut nn: Vec<bool> = (0..n).map(|i| matches!(f.vregs[i], IrTy::I16 | IrTy::I8)).collect();
    for r in f.param_regs.iter().flatten() {
        nn[r.0 as usize] = false;
    }
    let op_nn = |o: &Operand, nn: &[bool]| match o {
        Operand::Imm(v) => (v & 0xffff) < 0x8000,
        Operand::Reg(r) => nn[r.0 as usize],
        _ => false,
    };
    loop {
        let mut changed = false;
        for b in &f.blocks {
            for i in &b.insts {
                let Some(d) = i.def() else { continue };
                if !nn[d.0 as usize] {
                    continue;
                }
                let ok = match i {
                    Inst::Mov { src, .. } => op_nn(src, &nn),
                    Inst::Conv { kind: ConvKind::Zext, from: IrTy::I8, .. } => true,
                    Inst::Cmp { .. } => true,
                    Inst::Bin { op, dst, a, b } => match op {
                        BinOp::And => op_nn(a, &nn) || op_nn(b, &nn),
                        BinOp::ShrU => b.imm().is_some_and(|k| k & 0xffff >= 1),
                        BinOp::RemU | BinOp::RemS => op_nn(b, &nn) && op_nn(a, &nn),
                        BinOp::DivU => b.imm().is_some_and(|k| k & 0xffff >= 2) || op_nn(a, &nn),
                        BinOp::DivS | BinOp::ShrS => op_nn(a, &nn) && op_nn(b, &nn),
                        // A byte shifted by at most 7 (a scaled index) stays under 0x8000.
                        BinOp::Shl if matches!(a, Operand::Reg(r) if sm[r.0 as usize]) && b.imm().is_some_and(|k| (0..8).contains(&k)) => true,
                        BinOp::Add | BinOp::Mul | BinOp::Shl | BinOp::Or => f.is_signed(*dst) && op_nn(a, &nn) && op_nn(b, &nn),
                        _ => false,
                    },
                    // A byte widened later is non-negative; the byte itself
                    // is only used through the zext.
                    Inst::Load { dst, .. } => f.ty(*dst) == IrTy::I8 && false,
                    _ => false,
                };
                if !ok {
                    nn[d.0 as usize] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            // (Or the bits say so.)
            let ones = crate::bits::Ones::of(f);
            (0..n).filter(|&r| f.vregs[r] == IrTy::I16).for_each(|r| nn[r] |= ones.positive(&Operand::Reg(VReg(r as u32)), IrTy::I16));
            return nn;
        }
    }
}

/// `%q = lea [%p + %i*s]; ... load [%q + k]` with %i non-negative becomes
/// `load [%p + k + %i*s]` (same block, %p and %i not redefined between).
pub fn refold_signed_indexes(f: &mut Func) {
    let nn = nonneg(f);
    for bi in 0..f.blocks.len() {
        let n = f.blocks[bi].insts.len();
        for k in 0..n {
            let (q, a) = match &f.blocks[bi].insts[k] {
                Inst::Lea { dst, addr } => match addr.index {
                    Some((i, _)) if nn[i.0 as usize] && matches!(addr.base, Base::Reg(_) | Base::Global(_) | Base::Slot(_)) => (*dst, addr.clone()),
                    _ => continue,
                },
                _ => continue,
            };
            // A scaled index recomputed at every access costs more than one
            // shared pointer; refold those only when used once.
            let uses =
                f.blocks.iter().flat_map(|b| b.insts.iter().map(|i| i.uses()).chain(std::iter::once(b.term.uses()))).flatten().filter(|u| *u == q).count();
            if a.index.is_some_and(|(_, s)| s != 1) && uses > 1 {
                continue;
            }
            let regs = a.regs();
            for inst in &mut f.blocks[bi].insts[k + 1..n] {
                let fix = |ad: &mut Addr| {
                    if ad.base == Base::Reg(q) && ad.index.is_none() {
                        let mut na = a.clone();
                        na.offset += ad.offset;
                        *ad = na;
                    }
                };
                match inst {
                    Inst::Load { addr, .. } | Inst::Store { addr, .. } => fix(addr),
                    _ => {}
                }
                if let Some(d) = inst.def() {
                    if regs.contains(&d) || d == q {
                        break;
                    }
                }
            }
        }
    }
}

/// `p = &table[i]` as a place in a known object: `t = i * size` once, and
/// `p->member` is `table+member,x` with `t` in X. That needs no pointer in
/// direct page and no Y for the member. Where the pointer itself is wanted,
/// it is made there.
pub fn index_objects(f: &mut Func) -> bool {
    let (nn, defs, idom) = (nonneg(f), def_counts(f), dominators(f));
    let loops = find_loops(f);
    let depth = |b: usize| loops.iter().filter(|l| l.body.contains(&b)).count();
    for b in 0..f.blocks.len() {
        let mut k = 0;
        while k < f.blocks[b].insts.len() {
            let at = k;
            k += 1;
            let Inst::Lea { dst: q, addr } = &f.blocks[b].insts[at] else { continue };
            let (q, from) = (*q, addr.clone());
            let Some((i, scale)) = from.index else { continue };
            if !matches!(from.base, Base::Global(_) | Base::Slot(_)) || !nn[i.0 as usize] || defs[q.0 as usize] != 1 {
                continue;
            }
            let member = |a: &Addr| a.base == Base::Reg(q) && a.index.is_none();
            let (mut near, mut whole) = (vec![], vec![]);
            let mut fits = true;
            for (ub, block) in f.blocks.iter().enumerate() {
                let after = |uk: usize| if ub == b { uk > at } else { dominates(&idom, b, ub) };
                for (uk, inst) in block.insts.iter().enumerate() {
                    let n = inst.uses().iter().filter(|&&u| u == q).count();
                    if n == 0 {
                        continue;
                    }
                    fits &= after(uk);
                    match inst {
                        Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } if n == 1 && member(addr) => near.push((ub, uk)),
                        _ => whole.push((ub, uk)),
                    }
                }
                if block.term.uses().contains(&q) {
                    fits &= after(usize::MAX);
                    whole.push((ub, usize::MAX));
                }
            }
            if !fits || near.is_empty() {
                continue;
            }
            let (t, mut first) = (f.new_vreg(IrTy::I16), at);
            let by = Operand::Imm(scale as i64);
            f.blocks[b].insts.insert(
                at,
                match scale {
                    1 => Inst::Mov { dst: t, src: Operand::Reg(i) },
                    _ => Inst::Bin { op: BinOp::Mul, dst: t, a: Operand::Reg(i), b: by },
                },
            );
            f.signed[t.0 as usize] = true;
            first += 1;
            let to = Addr { index: Some((t, 1)), ..from };
            let moved = |(ub, uk): (usize, usize)| (ub, if ub == b && uk != usize::MAX { uk + 1 } else { uk });
            for (ub, uk) in near.into_iter().map(moved) {
                if let Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } = &mut f.blocks[ub].insts[uk] {
                    *addr = Addr { offset: to.offset + addr.offset, place: addr.place, ..to.clone() };
                }
            }
            f.blocks[b].insts[first] = Inst::Lea { dst: q, addr: to };
            match whole.into_iter().map(moved).collect::<Vec<_>>()[..] {
                [] => {
                    f.blocks[b].insts.remove(first);
                }
                [(ub, uk)] if ub != b && uk != usize::MAX && depth(ub) <= depth(b) => {
                    let lea = f.blocks[b].insts.remove(first);
                    f.blocks[ub].insts.insert(uk, lea);
                }
                _ => {}
            }
            return true;
        }
    }
    false
}

/// Registers in 0..0x8000 without assuming signed arithmetic never
/// overflows (programs written for 816-tcc may rely on wrapping): widened
/// bytes, masks, logical right shifts, compare results and copies of them.
pub fn nonneg_wrapping(f: &Func) -> Vec<bool> {
    let n = f.vregs.len();
    let mut nn: Vec<bool> = (0..n).map(|i| f.vregs[i] == IrTy::I16).collect();
    for r in f.param_regs.iter().flatten() {
        nn[r.0 as usize] = false;
    }
    let op_nn = |o: &Operand, nn: &[bool]| match o {
        Operand::Imm(v) => (v & 0xffff) < 0x8000,
        Operand::Reg(r) => nn[r.0 as usize],
        _ => false,
    };
    loop {
        let mut changed = false;
        for b in &f.blocks {
            for i in &b.insts {
                let Some(d) = i.def() else { continue };
                if !nn[d.0 as usize] {
                    continue;
                }
                let ok = match i {
                    Inst::Mov { src, .. } => op_nn(src, &nn),
                    Inst::Conv { kind: ConvKind::Zext, from: IrTy::I8, .. } => true,
                    Inst::Cmp { .. } => true,
                    Inst::Bin { op: BinOp::And, a, b, .. } => op_nn(a, &nn) || op_nn(b, &nn),
                    Inst::Bin { op: BinOp::ShrU, b, .. } => b.imm().is_some_and(|k| k & 0xffff >= 1),
                    Inst::Bin { op: BinOp::Or | BinOp::Xor, a, b, .. } => op_nn(a, &nn) && op_nn(b, &nn),
                    _ => false,
                };
                if !ok {
                    nn[d.0 as usize] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            return nn;
        }
    }
}

/// A signed comparison of two values known to be in 0..0x8000 is the
/// unsigned one, which the 65816 does without flipping sign bits
/// (`cmp`/`bcs` rather than `eor #$8000` on both sides).
pub fn unsign_compares(f: &mut Func) {
    let nn = nonneg_wrapping(f);
    let op_nn = |o: &Operand| match o {
        Operand::Imm(v) => (0..0x8000).contains(v),
        Operand::Reg(r) => nn[r.0 as usize],
        _ => false,
    };
    let unsigned = |cc: Cond| match cc {
        Cond::LtS => Cond::LtU,
        Cond::LeS => Cond::LeU,
        Cond::GtS => Cond::GtU,
        Cond::GeS => Cond::GeU,
        c => c,
    };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            if let Inst::Cmp { cc, ty: IrTy::I16, a, b, .. } = i {
                if cc.is_signed() && op_nn(a) && op_nn(b) {
                    *cc = unsigned(*cc);
                }
            }
        }
        if let Term::BrCmp { cc, ty: IrTy::I16, a, b, .. } = &mut b.term {
            if cc.is_signed() && op_nn(a) && op_nn(b) {
                *cc = unsigned(*cc);
            }
        }
    }
}
