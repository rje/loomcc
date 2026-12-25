//! Splits small local structures into registers.
//!
//! `struct vec d = minus(a, b);` is, after inlining, a chain of block copies
//! between frame slots. Where nothing takes a slot's address, each member is
//! a register instead, and the copies become moves that go away.

use loomcc_ir::*;
use std::collections::BTreeMap;

const LARGEST: u32 = 32;

/// The members of a slot: type by offset. None: it stays in memory.
type Parts = Option<BTreeMap<u32, IrTy>>;

fn slot_of(a: &Addr) -> Option<(usize, u32)> {
    match (&a.base, a.index) {
        (Base::Slot(s), None) => Some((s.0 as usize, u32::try_from(a.offset).ok()?)),
        _ => None,
    }
}

/// Slots with no use but plain accesses at fixed offsets and block copies.
fn candidates(f: &Func) -> Vec<Parts> {
    let mut parts: Vec<Parts> = f.slots.iter().map(|s| (s.size <= LARGEST).then(BTreeMap::new)).collect();
    for s in f.param_slots.iter().flatten() {
        parts[s.0 as usize] = None;
    }
    for b in &f.blocks {
        for i in &b.insts {
            let mut lose = |a: &Addr| {
                if let Base::Slot(s) = a.base {
                    parts[s.0 as usize] = None;
                }
            };
            match i {
                Inst::Load { addr, volatile, .. } | Inst::Store { addr, volatile, .. } => {
                    if *volatile || slot_of(addr).is_none() {
                        lose(addr);
                    }
                }
                Inst::Memcpy { dst, src, .. } => [dst, src].into_iter().filter(|a| slot_of(a).is_none()).for_each(lose),
                Inst::Memset { dst, .. } if slot_of(dst).is_none() => lose(dst),
                Inst::Lea { addr, .. } => lose(addr),
                Inst::Call { sret: Some(a), .. } => lose(a),
                _ => {}
            }
        }
        for o in b.insts.iter().flat_map(|i| i.operands()).chain(b.term.operands()) {
            if let Operand::Slot(s, _) = o {
                parts[s.0 as usize] = None;
            }
        }
    }
    parts
}

/// Adds a member; the slot stays in memory if it overlaps another one.
/// Whether anything changed.
fn add(parts: &mut Parts, size: u32, at: u32, ty: IrTy) -> bool {
    let Some(p) = parts else { return false };
    if p.get(&at) == Some(&ty) {
        return false;
    }
    let clash = at + ty.size() > size || p.iter().any(|(&o, t)| o < at + ty.size() && at < o + t.size());
    if clash {
        *parts = None;
    } else {
        p.insert(at, ty);
    }
    true
}

/// Members of `p` in `at..at + n`, or None if one lies across an end.
fn within(p: &BTreeMap<u32, IrTy>, at: u32, n: u32) -> Option<Vec<(u32, IrTy)>> {
    let v: Vec<_> = p.iter().map(|(&o, &t)| (o, t)).filter(|(o, t)| *o < at + n && at < o + t.size()).collect();
    v.iter().all(|(o, t)| *o >= at && o + t.size() <= at + n).then_some(v)
}

/// The 32-bit member that a shorter read at `at` lies in.
fn part_of_long(p: &BTreeMap<u32, IrTy>, at: u32, ty: IrTy) -> Option<u32> {
    let (&o, &t) = p.range(..=at).next_back()?;
    (t == IrTy::I32 && matches!(ty, IrTy::I8 | IrTy::I16) && at + ty.size() <= o + 4).then_some(o)
}

/// `dst` = what lies `by` bytes into a 32-bit value.
fn read_part(f: &mut Func, out: &mut Vec<Inst>, dst: VReg, long: VReg, by: u32) {
    let byte = f.ty(dst) == IrTy::I8;
    let mut to = if byte { f.new_vreg(IrTy::I16) } else { dst };
    let kind = if by == 0 { ConvKind::Trunc } else { ConvKind::Part(8 * by.min(2) as u8) };
    out.push(Inst::Conv { kind, dst: to, src: Operand::Reg(long), from: IrTy::I32 });
    if by == 3 {
        let high = f.new_vreg(IrTy::I16);
        out.push(Inst::Bin { op: BinOp::ShrU, dst: high, a: Operand::Reg(to), b: Operand::Imm(8) });
        to = high;
    }
    if byte {
        out.push(Inst::Conv { kind: ConvKind::Trunc, dst, src: Operand::Reg(to), from: IrTy::I16 });
    }
}

/// Both sides of every block copy get the same members.
fn agree(f: &Func, parts: &mut [Parts], fills: &[bool]) {
    let copies: Vec<&Inst> = f.blocks.iter().flat_map(|b| &b.insts).filter(|i| matches!(i, Inst::Memcpy { .. } | Inst::Memset { .. })).collect();
    let size = |s: usize| f.slots[s].size;
    // First the members that something reads or writes, then the bytes in
    // between that are only copied along.
    for &fill in fills {
        loop {
            let mut changed = false;
            for i in &copies {
                let (sides, n) = match i {
                    Inst::Memcpy { dst, src, size } => (vec![slot_of(dst), slot_of(src)], *size),
                    Inst::Memset { dst, size, .. } => (vec![slot_of(dst)], *size),
                    _ => unreachable!(),
                };
                for &(s, at) in sides.iter().flatten() {
                    let Some(p) = &parts[s] else { continue };
                    let Some(mut v) = within(p, at, n) else {
                        parts[s] = None;
                        changed = true;
                        continue;
                    };
                    if fill {
                        let mut o = at;
                        while o < at + n {
                            if let Some((m, t)) = v.iter().find(|(m, _)| *m == o) {
                                o = m + t.size();
                                continue;
                            }
                            let free = |x: u32| x < at + n && !v.iter().any(|(m, _)| *m == x);
                            let t = if o % 2 == 0 && free(o + 1) { IrTy::I16 } else { IrTy::I8 };
                            v.push((o, t));
                            changed |= add(&mut parts[s], size(s), o, t);
                            o += t.size();
                        }
                    }
                    for &(d, to) in sides.iter().flatten().filter(|x| **x != (s, at)) {
                        for (o, t) in &v {
                            changed |= add(&mut parts[d], size(d), o - at + to, *t);
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
}

pub fn split_slots(f: &mut Func) -> bool {
    let mut parts = candidates(f);
    if parts.iter().all(|p| p.is_none()) {
        return false;
    }
    // First the long members, so that one that is read in part
    // (`(short)(d.x >> 8)`) is known when that is seen.
    for long in [true, false] {
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            let (addr, ty, load) = match i {
                Inst::Load { dst, addr, .. } => (addr, f.ty(*dst), true),
                Inst::Store { addr, ty, .. } => (addr, *ty, false),
                _ => continue,
            };
            if (ty == IrTy::I32) != long {
                continue;
            }
            if let Some((s, at)) = slot_of(addr) {
                if !(load && parts[s].as_ref().is_some_and(|p| part_of_long(p, at, ty).is_some())) {
                    add(&mut parts[s], f.slots[s].size, at, ty);
                }
            }
        }
        agree(f, &mut parts, if long { &[false] } else { &[false, true] });
    }
    let unset = verify::unset_reads(f);
    let regs: Vec<Option<BTreeMap<u32, (VReg, IrTy)>>> =
        parts.iter().map(|p| p.as_ref().map(|p| p.iter().map(|(&o, &t)| (o, (f.new_vreg(t), t))).collect())).collect();
    // The register of the member at an address, and all of a block's with
    // their offsets in it.
    let one = |a: &Addr| slot_of(a).and_then(|(s, at)| regs[s].as_ref().map(|r| r[&at].0));
    let inside = |s: usize, at: u32, ty: IrTy| {
        let r = regs[s].as_ref()?;
        let from = part_of_long(parts[s].as_ref()?, at, ty)?;
        Some((r[&from].0, at - from))
    };
    let all = |a: &Addr, n: u32| -> Option<Vec<(u32, VReg, IrTy)>> {
        let (s, at) = slot_of(a)?;
        Some(regs[s].as_ref()?.range(at..at + n).map(|(o, (r, t))| (o - at, *r, *t)).collect())
    };
    let moved = |a: &Addr, by: u32| Addr { offset: a.offset + by as i64, ..a.clone() };
    let mut did = false;
    for b in 0..f.blocks.len() {
        let old = std::mem::take(&mut f.blocks[b].insts);
        let mut out = Vec::with_capacity(old.len());
        for i in old {
            let before = out.len();
            match &i {
                Inst::Load { dst, addr, .. } => match slot_of(addr).and_then(|(s, at)| inside(s, at, f.ty(*dst))) {
                    Some((long, by)) => read_part(f, &mut out, *dst, long, by),
                    None => out.extend(one(addr).map(|r| Inst::Mov { dst: *dst, src: Operand::Reg(r) })),
                },
                Inst::Store { addr, src, .. } => out.extend(one(addr).map(|r| Inst::Mov { dst: r, src: src.clone() })),
                Inst::Memset { dst, val, size } => {
                    let v = *val as i64 * 0x0101_0101;
                    out.extend(all(dst, *size).into_iter().flatten().map(|(_, r, t)| Inst::Mov { dst: r, src: Operand::Imm(t.zext(v)) }));
                }
                Inst::Memcpy { dst, src, size } => match (all(dst, *size), all(src, *size)) {
                    (Some(d), Some(s)) => out.extend(d.iter().zip(&s).map(|(d, s)| Inst::Mov { dst: d.1, src: Operand::Reg(s.1) })),
                    (Some(d), None) => out.extend(d.iter().map(|(o, r, _)| Inst::Load { dst: *r, addr: moved(src, *o), volatile: false })),
                    (None, Some(s)) => {
                        out.extend(s.iter().map(|(o, r, t)| Inst::Store { addr: moved(dst, *o), src: Operand::Reg(*r), ty: *t, volatile: false }))
                    }
                    (None, None) => {}
                },
                _ => {}
            }
            if out.len() == before {
                out.push(i);
            } else {
                did = true;
            }
        }
        f.blocks[b].insts = out;
    }
    if did {
        // A structure may be copied before all of it is set; a register may not.
        let new = verify::unset_reads(f).into_iter().filter(|r| !unset.contains(r)).collect::<Vec<_>>();
        for r in new {
            f.blocks[0].insts.insert(0, Inst::Mov { dst: r, src: Operand::Imm(0) });
        }
    }
    did
}

/// `heap[i] = heap[j]`: a small structure in an array is copied by words that
/// are found with an index. (A block copy has a pointer of 24 bits for each
/// side; to and from fixed places it is as good.)
pub fn copy_by_words(f: &mut Func) -> bool {
    let mut did = false;
    for b in 0..f.blocks.len() {
        if !f.blocks[b].insts.iter().any(|i| matches!(i, Inst::Memcpy { .. })) {
            continue;
        }
        let mut out = vec![];
        for i in std::mem::take(&mut f.blocks[b].insts) {
            let Inst::Memcpy { dst, src, size: size @ 1..=16 } = &i else {
                out.push(i);
                continue;
            };
            if dst.index.is_none() && src.index.is_none() && *size > 2 {
                out.push(i);
                continue;
            }
            let ty = if *size == 1 { IrTy::I8 } else { IrTy::I16 };
            let mut scaled = |a: &Addr| match a.index {
                Some((r, by)) if by > 1 => {
                    let t = f.new_vreg(IrTy::I16);
                    f.signed[t.0 as usize] = true;
                    out.push(Inst::Bin { op: BinOp::Mul, dst: t, a: Operand::Reg(r), b: Operand::Imm(by as i64) });
                    Addr { index: Some((t, 1)), ..a.clone() }
                }
                _ => a.clone(),
            };
            let (dst, src) = (scaled(dst), scaled(src));
            // (The last word of an odd size shares a byte with the one before.)
            for at in (0..*size / 2 * 2).step_by(2).chain((size % 2 == 1).then(|| size.saturating_sub(2))) {
                let v = f.new_vreg(ty);
                let part = |a: &Addr| Addr { offset: a.offset + at as i64, ..a.clone() };
                out.push(Inst::Load { dst: v, addr: part(&src), volatile: false });
                out.push(Inst::Store { addr: part(&dst), src: Operand::Reg(v), ty, volatile: false });
            }
            did = true;
        }
        f.blocks[b].insts = out;
    }
    did
}
