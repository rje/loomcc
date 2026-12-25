//! Stores that the 65816 can do with less: it works with words, or on memory
//! directly.

use crate::memory::{written, Roots};
use loomcc_ir::*;
use std::collections::HashSet;

fn redefines(i: &Inst, a: &Addr) -> bool {
    i.def().is_some_and(|d| a.regs().contains(&d))
}

/// `u16 t[4] = {a, b};` clears the array and then fills it: only what is not
/// filled needs to be cleared.
pub fn cleared_first(f: &mut Func) {
    let roots = Roots::of(f);
    for b in &mut f.blocks {
        let mut k = 0;
        while k < b.insts.len() {
            k += 1;
            let Inst::Memset { dst, val, size } = &b.insts[k - 1] else { continue };
            let (Base::Slot(_), None) = (&dst.base, dst.index) else { continue };
            let (from, size) = (dst.offset, *size as usize);
            let mut left = vec![true; size];
            for i in &b.insts[k..] {
                match i {
                    Inst::Store { addr, ty, volatile: false, .. } if addr.base == dst.base && addr.index.is_none() => {
                        let at = addr.offset - from;
                        (at..at + ty.size() as i64).filter(|n| (0..size as i64).contains(n)).for_each(|n| left[n as usize] = false);
                    }
                    Inst::Load { dst: d, addr, volatile: false } if !roots.overlap(addr, f.vregs[d.0 as usize].size(), dst, size as u32) => {}
                    Inst::Load { .. } | Inst::Store { .. } | Inst::Call { .. } | Inst::Memcpy { .. } | Inst::Memset { .. } => break,
                    _ => {}
                }
            }
            let Some(first) = left.iter().position(|l| *l) else {
                b.insts.remove(k - 1);
                k -= 1;
                continue;
            };
            let last = left.iter().rposition(|l| *l).unwrap();
            if last + 1 - first < size {
                let dst = Addr { offset: from + first as i64, ..dst.clone() };
                b.insts[k - 1] = Inst::Memset { dst, val: *val, size: (last + 1 - first) as u32 };
            }
        }
    }
}

/// `seed ^= seed << 7; seed ^= seed >> 9;` stores `seed` once, if nothing but
/// reads of other things is in between. (More, and an interrupt handler could
/// miss what it had to see.)
pub fn overwritten(f: &mut Func) {
    let roots = Roots::of(f);
    for b in &mut f.blocks {
        for k in (0..b.insts.len()).rev() {
            let Inst::Store { ty, addr, volatile: false, .. } = &b.insts[k] else { continue };
            if !matches!(addr.base, Base::Global(_) | Base::Slot(_)) {
                continue;
            }
            let mut again = false;
            for i in &b.insts[k + 1..] {
                match i {
                    Inst::Store { ty: t, addr: a, volatile: false, .. } => {
                        again = a == addr && t.size() >= ty.size();
                        break;
                    }
                    Inst::Load { dst, addr: a, volatile: false } if !roots.overlap(a, f.vregs[dst.0 as usize].size(), addr, ty.size()) => {}
                    Inst::Mov { .. } | Inst::Bin { .. } | Inst::Un { .. } | Inst::Conv { .. } | Inst::Cmp { .. } | Inst::Lea { .. } => {}
                    Inst::MulWide { .. } | Inst::AddWord { .. } => {}
                    _ => break,
                }
                if redefines(i, addr) {
                    break;
                }
            }
            if again {
                b.insts.remove(k);
            }
        }
    }
}

/// Two constant bytes side by side are one word: no 8-bit mode for them.
pub fn bytes_to_words(f: &mut Func) {
    let roots = Roots::of(f);
    let byte = |i: &Inst| match i {
        Inst::Store { ty: IrTy::I8, addr, src: Operand::Imm(v), volatile: false } if !matches!(addr.base, Base::Abs(_)) => Some((addr.clone(), *v as u8)),
        _ => None,
    };
    let narrow = |i: Option<&Inst>| matches!(i, Some(Inst::Store { ty: IrTy::I8, .. }));
    for b in &mut f.blocks {
        let mut k = 0;
        while k < b.insts.len() {
            k += 1;
            let Some((first, v)) = byte(&b.insts[k - 1]) else { continue };
            // The other one, up to which nothing touches the first.
            let mut found = None;
            for (j, i) in b.insts.iter().enumerate().skip(k) {
                if let Some((second, w)) = byte(i).filter(|(a, _)| a.base == first.base && a.index == first.index) {
                    match second.offset - first.offset {
                        1 => found = Some((j, first.clone(), v as i64 | (w as i64) << 8)),
                        -1 => found = Some((j, second, w as i64 | (v as i64) << 8)),
                        _ => {}
                    }
                    if found.is_some() {
                        break;
                    }
                }
                let reads = match i {
                    Inst::Load { addr, dst, .. } => Some((addr, f.vregs[dst.0 as usize].size())),
                    Inst::Memcpy { src, size, .. } => Some((src, *size)),
                    _ => None,
                };
                let touches = |(a, n): (&Addr, u32)| roots.overlap(a, n, &first, 1);
                let volatile = matches!(i, Inst::Load { volatile: true, .. } | Inst::Store { volatile: true, .. } | Inst::Call { .. });
                if volatile || redefines(i, &first) || written(i).is_some_and(touches) || reads.is_some_and(touches) {
                    break;
                }
            }
            let Some((j, addr, word)) = found else { continue };
            // Between other bytes it is in 8-bit mode already.
            let before = k > 1 && narrow(b.insts.get(k - 2));
            if j == k && before && narrow(b.insts.get(j + 1)) {
                continue;
            }
            b.insts[j] = Inst::Store { ty: IrTy::I16, addr, src: Operand::Imm(word), volatile: false };
            b.insts.remove(k - 1);
            k -= 1;
        }
    }
}

/// `n = count; ...; count = n + 1`, with the same `count` still in memory: that
/// is stepped, and nobody has to have kept `n`. `near` are the variables that
/// `inc` reaches.
pub fn step_in_memory(f: &mut Func, near: &HashSet<String>) {
    let defs = crate::copy::def_counts(f);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let roots = Roots::of(f);
    let preds = f.preds();
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::Store { ty: ty @ (IrTy::I8 | IrTy::I16), addr, src: Operand::Reg(y), volatile: false } = &f.blocks[b].insts[k] else { continue };
            let Some(Inst::Bin { op: op @ (BinOp::Add | BinOp::Sub), a: Operand::Reg(v), b: Operand::Imm(n), .. }) =
                k.checked_sub(1).map(|j| &f.blocks[b].insts[j]).filter(|i| i.def() == Some(*y))
            else {
                continue;
            };
            let one = matches!(ty.sext(*n), 1 | -1);
            let named = matches!(&addr.base, Base::Global(g) if near.contains(g)) && addr.index.is_none();
            // (With no other use, that is what comes out anyway.)
            if !one || !named || defs[y.0 as usize] != 1 || uses[y.0 as usize] != 1 || defs[v.0 as usize] != 1 || uses[v.0 as usize] < 2 {
                continue;
            }
            // Back to where the number came from.
            let (ty, addr, op, n) = (*ty, addr.clone(), *op, *n);
            let (mut at, mut left, mut v, mut same) = ((b, k - 1), 8, *v, false);
            while left > 0 {
                if at.1 == 0 {
                    let [p] = preds[at.0][..] else { break };
                    at = (p.0 as usize, f.blocks[p.0 as usize].insts.len());
                    left -= 1;
                    continue;
                }
                at.1 -= 1;
                match &f.blocks[at.0].insts[at.1] {
                    Inst::Load { dst, addr: from, volatile: false } if *dst == v => {
                        same = *from == addr && f.ty(*dst).size() >= ty.size();
                        break;
                    }
                    Inst::Conv { kind: ConvKind::Zext | ConvKind::Sext | ConvKind::Any, dst, src: Operand::Reg(r), .. }
                        if *dst == v && defs[r.0 as usize] == 1 =>
                    {
                        v = *r
                    }
                    Inst::Call { .. } => break,
                    i if i.def() == Some(v) || written(i).is_some_and(|(a, n)| roots.overlap(a, n, &addr, ty.size())) => break,
                    _ => {}
                }
            }
            if same {
                let (now, then) = (f.new_vreg(ty), f.new_vreg(ty));
                let by = Operand::Imm(if ty.sext(n) == 1 { 1 } else { -1 } & if ty == IrTy::I8 { 0xff } else { 0xffff });
                let step = Inst::Bin { op, dst: then, a: Operand::Reg(now), b: by };
                let store = Inst::Store { ty, addr: addr.clone(), src: Operand::Reg(then), volatile: false };
                f.blocks[b].insts.splice(k - 1..=k, [Inst::Load { dst: now, addr, volatile: false }, step, store]);
                // (Counts of new registers are not needed: this one is done.)
                return step_in_memory(f, near);
            }
        }
    }
}
