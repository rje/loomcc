//! Last changes to a function, for how the 65816 reaches things. They would
//! hide from the other passes what is computed, so they come after them.

use crate::bits::{Ones, Origin};
use crate::copy::{def_counts, dominates, dominators};
use crate::licm::find_loops;
use crate::range::nonneg;
use loomcc_ir::*;
use std::collections::BTreeMap;

/// Tables of `k << n` or `k >> n`, by operation, constant and length.
type Tables = BTreeMap<(bool, u16, usize), String>;

pub fn finish(m: &mut Module, check: bool) {
    let mut tables = Tables::new();
    for f in &mut m.funcs {
        shifts_of_constants(f, &m.private, &mut tables);
        while crate::sink::sink(f) {}
        index_globals(f);
        signed_by_flipping(f);
        use_low_bytes(f);
        use_widened(f);
        crate::bits::widen_loosely(f);
        crate::copy::propagate(f);
        crate::dce::dce(f);
        if check {
            if let Err(e) = verify::verify_func(f) {
                panic!("internal IR error in the last pass: {e}\n{}", print_func(f));
            }
        }
    }
    for ((left, k, n), name) in tables {
        let bytes = (0..n).flat_map(|i| if left { k << i } else { k >> i }.to_le_bytes()).collect::<Vec<u8>>();
        m.globals.push(Global { name, size: bytes.len() as u32, align: 2, section: Section::Rodata, exported: false, init: Some((bytes, vec![])) });
    }
}

/// `1 << n` is a loop of single shifts, or one look into a table if `n` is
/// known to be small.
fn shifts_of_constants(f: &mut Func, private: &str, tables: &mut Tables) {
    let ones = Ones::of(f);
    for b in 0..f.blocks.len() {
        let mut k = 0;
        while k < f.blocks[b].insts.len() {
            let i = &f.blocks[b].insts[k];
            k += 1;
            let Inst::Bin { op: op @ (BinOp::Shl | BinOp::ShrU), dst, a: Operand::Imm(v), b: n @ Operand::Reg(r) } = i else { continue };
            let most = ones.operand(n, f.ty(*r)) as usize;
            if f.ty(*dst) != IrTy::I16 || !(1..16).contains(&most) || !matches!(f.ty(*r), IrTy::I8 | IrTy::I16) {
                continue;
            }
            let (left, dst, r) = (*op == BinOp::Shl, *dst, *r);
            let next = tables.len();
            let key = (left, *v as u16, most + 1);
            let name = tables.entry(key).or_insert_with(|| format!("{private}k{next}_shifted")).clone();
            let mut index = r;
            if f.ty(r) == IrTy::I8 {
                index = f.new_vreg(IrTy::I16);
                f.blocks[b].insts.insert(k - 1, Inst::Conv { kind: ConvKind::Zext, dst: index, src: Operand::Reg(r), from: IrTy::I8 });
                k += 1;
            }
            let addr = Addr { base: Base::Global(name), offset: 0, index: Some((index, 2)), place: Place::default() };
            f.blocks[b].insts[k - 1] = Inst::Load { dst, addr, volatile: false };
        }
    }
}

/// The 65816 shifts right without a sign only: `x >> n` is then
/// `((x >>> n) ^ s) - s` for the sign's place `s` after the shift, which beats
/// `cmp #$8000 / ror a` for each place from 3 up. The subtraction joins one
/// that follows, as does that of a byte's sign.
fn signed_by_flipping(f: &mut Func) {
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    for b in 0..f.blocks.len() {
        let old = std::mem::take(&mut f.blocks[b].insts);
        let mut out = Vec::with_capacity(old.len());
        for (k, i) in old.iter().enumerate() {
            let (dst, first, place) = match i {
                Inst::Bin { op: BinOp::ShrS, dst, a, b: b @ Operand::Imm(n @ 3..=14) } if f.ty(*dst) == IrTy::I16 => {
                    let t = f.new_vreg(IrTy::I16);
                    (*dst, Inst::Bin { op: BinOp::ShrU, dst: t, a: a.clone(), b: b.clone() }, 0x8000 >> n)
                }
                Inst::Conv { kind: ConvKind::Sext, dst, src, from: IrTy::I8 } if f.ty(*dst) == IrTy::I16 && uses[dst.0 as usize] == 1 => {
                    match old.get(k + 1) {
                        Some(Inst::Bin { op: BinOp::Add | BinOp::Sub, a, b: Operand::Imm(_), .. }) if *a == Operand::Reg(*dst) => {}
                        _ => {
                            out.push(i.clone());
                            continue;
                        }
                    }
                    let t = f.new_vreg(IrTy::I16);
                    (*dst, Inst::Conv { kind: ConvKind::Zext, dst: t, src: src.clone(), from: IrTy::I8 }, 0x80)
                }
                _ => {
                    out.push(i.clone());
                    continue;
                }
            };
            let t = first.def().unwrap();
            let u = f.new_vreg(IrTy::I16);
            out.push(first);
            out.push(Inst::Bin { op: BinOp::Xor, dst: u, a: Operand::Reg(t), b: Operand::Imm(place) });
            out.push(Inst::Bin { op: BinOp::Add, dst, a: Operand::Reg(u), b: Operand::Imm(0x10000 - place) });
        }
        f.blocks[b].insts = out;
    }
    crate::bits::simplify(f);
    crate::copy::propagate(f);
    crate::dce::dce(f);
}

/// `p = &table[i]; *p = *p | 1;` is `table,x` twice: making the pointer costs
/// more than loading X again.
fn index_globals(f: &mut Func) {
    let (positive, defs, idom) = (nonneg(f), def_counts(f), dominators(f));
    let loops = find_loops(f);
    let depth = |b: usize| loops.iter().filter(|l| l.body.contains(&b)).count();
    let once = |r: VReg| defs[r.0 as usize] == 1 || defs[r.0 as usize] == 0;
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::Lea { dst, addr } = &f.blocks[b].insts[k] else { continue };
            let Some((i, scale)) = addr.index else { continue };
            if !matches!(addr.base, Base::Global(_)) || !positive[i.0 as usize] || !once(*dst) || !once(i) {
                continue;
            }
            let (q, from) = (*dst, addr.clone());
            let mut places = vec![];
            let mut fits = true;
            for (ub, block) in f.blocks.iter().enumerate() {
                for (uk, inst) in block.insts.iter().enumerate() {
                    let n = inst.uses().iter().filter(|&&u| u == q).count();
                    if n == 0 {
                        continue;
                    }
                    let near = match inst {
                        Inst::Load { addr, dst, .. } => addr.base == Base::Reg(q) && addr.index.is_none() && f.ty(*dst).size() <= 2,
                        Inst::Store { addr, ty, .. } => addr.base == Base::Reg(q) && addr.index.is_none() && ty.size() <= 2,
                        _ => false,
                    };
                    let after = if ub == b { uk > k } else { dominates(&idom, b, ub) };
                    fits &= n == 1 && near && after && depth(ub) == depth(b);
                    places.push((ub, uk));
                }
                fits &= !block.term.uses().contains(&q);
            }
            if !fits || places.is_empty() || places.len() > if scale == 1 { 4 } else { 1 } {
                continue;
            }
            for (ub, uk) in places {
                if let Inst::Load { addr, .. } | Inst::Store { addr, .. } = &mut f.blocks[ub].insts[uk] {
                    *addr = Addr { offset: from.offset + addr.offset, place: addr.place, ..from.clone() };
                }
            }
        }
    }
}

/// Where a byte is stored or computed with, the word it was cut from does as
/// well: cutting it off is then no step of its own.
fn use_low_bytes(f: &mut Func) {
    let from = Origin::of(f);
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let whole = |o: &Operand| match from.find(f, o, (b, k)) {
                Some(Inst::Conv { kind: ConvKind::Trunc, src: s @ Operand::Reg(r), .. }) if f.ty(*r) == IrTy::I16 => Some(s.clone()),
                _ => None,
            };
            let new = match &f.blocks[b].insts[k] {
                Inst::Store { src, ty: IrTy::I8, .. } => (whole(src), None),
                Inst::Bin { op, dst, a, b } if op.low_bits() && f.ty(*dst) == IrTy::I8 => (whole(a), if *op == BinOp::Shl { None } else { whole(b) }),
                _ => continue,
            };
            match &mut f.blocks[b].insts[k] {
                Inst::Store { src: a, .. } => *a = new.0.unwrap_or(a.clone()),
                Inst::Bin { a, b, .. } => {
                    *a = new.0.unwrap_or(a.clone());
                    *b = new.1.unwrap_or(b.clone());
                }
                _ => {}
            }
        }
    }
}

/// A byte and the same byte widened need one home, not two, if whoever wants
/// the byte takes the word.
fn use_widened(f: &mut Func) {
    let (defs, idom) = (def_counts(f), dominators(f));
    let once = |r: VReg| defs[r.0 as usize] == 1;
    let mut wide = vec![];
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, i) in block.insts.iter().enumerate() {
            if let Inst::Conv { kind: ConvKind::Zext, dst, src: Operand::Reg(r), from: IrTy::I8 } = i {
                if f.ty(*dst) == IrTy::I16 && f.ty(*r) == IrTy::I8 && once(*dst) && once(*r) {
                    wide.push((*r, *dst, b, k));
                }
            }
        }
    }
    for (r, w, b, k) in wide {
        let is = |o: &Operand| *o == Operand::Reg(r);
        let reads = |ub: usize, uk: usize| (ub, uk) != (b, k) && f.blocks[ub].insts[uk].uses().contains(&r);
        let mut places = vec![];
        let mut fits = true;
        for ub in 0..f.blocks.len() {
            let after = |uk: usize| if ub == b { uk > k } else { dominates(&idom, b, ub) };
            for uk in (0..f.blocks[ub].insts.len()).filter(|&uk| reads(ub, uk)) {
                fits &= after(uk)
                    && match &f.blocks[ub].insts[uk] {
                        Inst::Store { addr, ty, .. } => *ty == IrTy::I8 && !addr.regs().contains(&r),
                        Inst::Bin { op, dst, b, .. } => op.low_bits() && f.ty(*dst) == IrTy::I8 && !(*op == BinOp::Shl && is(b)),
                        _ => false,
                    };
                places.push((ub, Some(uk)));
            }
            if f.blocks[ub].term.uses().contains(&r) {
                fits &=
                    after(usize::MAX) && matches!(&f.blocks[ub].term, Term::BrCmp { cc, ty: IrTy::I8, a, b: Operand::Imm(_), .. } if is(a) && !cc.is_signed());
                places.push((ub, None));
            }
        }
        if !fits {
            continue;
        }
        let word = |o: &mut Operand| {
            if *o == Operand::Reg(r) {
                *o = Operand::Reg(w);
            }
        };
        for (ub, uk) in places {
            match uk.map(|uk| &mut f.blocks[ub].insts[uk]) {
                Some(Inst::Store { src, .. }) => word(src),
                Some(Inst::Bin { a, b, .. }) => {
                    word(a);
                    word(b);
                }
                _ => {
                    if let Term::BrCmp { ty, a, b, .. } = &mut f.blocks[ub].term {
                        *b = Operand::Imm(IrTy::I8.zext(b.imm().unwrap_or(0)));
                        *ty = IrTy::I16;
                        word(a);
                    }
                }
            }
        }
    }
}
