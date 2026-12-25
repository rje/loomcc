//! Last changes to a function, for how the 65816 reaches things. They would
//! hide from the other passes what is computed, so they come after them.

use crate::bits::{Ones, Origin};
use crate::copy::{def_counts, dominates, dominators};
use crate::licm::find_loops;
use crate::range::nonneg;
use loomcc_ir::*;
use std::collections::{BTreeMap, HashSet};

/// Tables of `k << n` or `k >> n`, or of what is left without those bits, by
/// operation, constant and length.
type Tables = BTreeMap<(bool, bool, u16, usize), String>;

pub fn finish(m: &mut Module, small: bool, check: bool) {
    let mut tables = Tables::new();
    let near = m.near_globals().map(|g| g.name.clone()).collect();
    let ours: HashSet<String> = m.funcs.iter().map(|f| f.name.clone()).collect();
    for f in &mut m.funcs {
        crate::count::bytes_by_words(f);
        single_bits(f);
        shifts_of_constants(f, &m.private, &mut tables);
        crate::licm::reduce(f, 3);
        crate::widen::scale_once(f);
        crate::widen::scale_in_block(f);
        offsets_in_place(f);
        whole_products(f);
        if !small {
            products_by_shifts(f);
        }
        crate::bits::shift_once(f, false);
        crate::bits::compare_as_bytes(f);
        crate::bits::compare_the_byte(f);
        while crate::sink::sink(f) {}
        crate::sink::to_one_side(f);
        index_globals(f);
        crate::bits::shift_once(f, true);
        crate::bits::simplify(f);
        signed_by_flipping(f);
        use_low_bytes(f);
        use_widened(f);
        crate::bits::flip(f);
        crate::bits::shift_by_swapping(f);
        crate::bits::widen_loosely(f);
        crate::copy::propagate(f);
        middle_products(f);
        high_words(f);
        remainders(f);
        add_words(f);
        crate::dce::dce(f);
        crate::stores::overwritten(f);
        crate::stores::bytes_to_words(f);
        crate::stores::step_in_memory(f, &near);
        negate_by_subtracting(f);
        crate::sink::read_again(f);
        crate::sink::longs_in_place(f);
        crate::sink::long_loads(f);
        crate::sink::order_loads(f);
        pair_divisions(f);
        crate::sink::arguments_last(f, &|n| !ours.contains(n));
        if check {
            if let Err(e) = verify::verify_func(f) {
                panic!("internal IR error in the last pass: {e}\n{}", print_func(f));
            }
        }
    }
    for ((left, others, k, n), name) in tables {
        let word = |i| if left { k << i } else { k >> i } ^ if others { 0xffff } else { 0 };
        let bytes = (0..n).flat_map(|i| word(i).to_le_bytes()).collect::<Vec<u8>>();
        m.globals.push(Global { name, size: bytes.len() as u32, align: 2, section: Section::Rodata, exported: false, init: Some((bytes, vec![])) });
    }
}

/// `x >> n & 1`: the bit is found by a mask from a table instead of being
/// brought down step by step.
fn single_bits(f: &mut Func) {
    let (ones, from) = (Ones::of(f), Origin::of(f));
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    for b in 0..f.blocks.len() {
        let mut k = 0;
        while k < f.blocks[b].insts.len() {
            k += 1;
            let Inst::Bin { op: BinOp::And, dst, a: a @ Operand::Reg(r), b: Operand::Imm(1) } = &f.blocks[b].insts[k - 1] else { continue };
            let Some(Inst::Bin { op: BinOp::ShrU | BinOp::ShrS, a: x, b: n @ Operand::Reg(count), .. }) = from.find(f, a, (b, k - 1)) else { continue };
            if f.ty(*dst) != IrTy::I16 || uses[r.0 as usize] != 1 || ones.operand(n, f.ty(*count)) > 15 {
                continue;
            }
            // (Mask, what it leaves, whether it is anything.)
            let (dst, x, n) = (*dst, x.clone(), n.clone());
            let (m, y) = (f.new_vreg(IrTy::I16), f.new_vreg(IrTy::I16));
            let bit = Inst::Bin { op: BinOp::Shl, dst: m, a: Operand::Imm(1), b: n };
            let left = Inst::Bin { op: BinOp::And, dst: y, a: x, b: Operand::Reg(m) };
            let any = Inst::Cmp { cc: Cond::Ne, ty: IrTy::I16, dst, a: Operand::Reg(y), b: Operand::Imm(0) };
            f.blocks[b].insts.splice(k - 1..k, [bit, left, any]);
            k += 2;
            // A branch asks nothing else.
            if let Term::BrCmp { cc: Cond::Eq | Cond::Ne, a, b: Operand::Imm(0), .. } | Term::Br { cond: a, .. } = &mut f.blocks[b].term {
                if *a == Operand::Reg(dst) {
                    *a = Operand::Reg(y);
                }
            }
        }
    }
    crate::dce::dce(f);
}

/// `1 << n` is a loop of single shifts, or one look into a table if `n` is
/// known to be small. `x & ~(1 << n)` has a table of its own.
fn shifts_of_constants(f: &mut Func, private: &str, tables: &mut Tables) {
    let ones = Ones::of(f);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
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
            let (left, mut dst, r, v) = (*op == BinOp::Shl, *dst, *r, *v as u16);
            let others = match f.blocks[b].insts.get(k) {
                Some(Inst::Un { op: UnOp::Not, dst: d, a: Operand::Reg(a) }) if *a == dst && uses[dst.0 as usize] == 1 => {
                    dst = *d;
                    f.blocks[b].insts.remove(k);
                    true
                }
                _ => false,
            };
            let next = tables.len();
            let key = (left, others, v, most + 1);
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

/// `table[i + 3]` or `table[i - 1]`: the 3 costs nothing as part of the
/// address, if the sum does not wrap round.
pub fn offsets_in_place(f: &mut Func) {
    let (ones, from) = (Ones::of(f), Origin::of(f));
    // Sums used as indexes alone.
    let mut other = vec![false; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            let mut all = i.uses();
            for a in i.addrs() {
                if let (Base::Global(_), Some((r, _))) = (&a.base, a.index) {
                    all.remove(all.iter().position(|u| *u == r).unwrap());
                }
            }
            all.iter().for_each(|r| other[r.0 as usize] = true);
        }
        b.term.uses().iter().for_each(|r| other[r.0 as usize] = true);
    }
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let better = |a: &Addr| -> Option<Addr> {
                let (Base::Global(_), Some((r, s))) = (&a.base, a.index) else { return None };
                if other[r.0 as usize] {
                    return None;
                }
                let Some(Inst::Bin { op: op @ (BinOp::Add | BinOp::Sub), a: x, b: y, .. }) = from.find(f, &Operand::Reg(r), (b, k)) else { return None };
                let ((Operand::Reg(i), Operand::Imm(n)) | (Operand::Imm(n), Operand::Reg(i))) = (x, y) else { return None };
                if f.ty(*i) != IrTy::I16 || *op == BinOp::Sub && y.imm().is_none() {
                    return None;
                }
                let n = if *op == BinOp::Add { *n } else { -*n };
                // (The register holds there what it held when the sum was made.)
                let most = ones.operand_at(&Operand::Reg(*i), IrTy::I16, (b, k)) as i64;
                let back = -IrTy::I16.sext(n);
                let n = if back > 0 && back <= ones.least_at(*i, (b, k)) as i64 { -back } else { IrTy::I16.zext(n) };
                let fits = (most + n.max(0)) * s as i64 <= 0xffff;
                (fits && (-0x100..0x2000).contains(&(a.offset + n * s as i64))).then(|| Addr {
                    offset: a.offset + n * s as i64,
                    index: Some((*i, s)),
                    ..a.clone()
                })
            };
            let new = match &f.blocks[b].insts[k] {
                Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } => better(addr),
                _ => None,
            };
            if let (Some(new), Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. }) = (new, &mut f.blocks[b].insts[k]) {
                *addr = new;
            }
        }
    }
}

/// `score * 10` for a long: the multiplication takes about 400 cycles, a shift
/// by one place 9 and an addition 28.
fn products_by_shifts(f: &mut Func) {
    const MOST: u32 = 200;
    for b in 0..f.blocks.len() {
        for k in (0..f.blocks[b].insts.len()).rev() {
            let Inst::Bin { op: BinOp::Mul, dst, a: Operand::Reg(x), b: Operand::Imm(by) } = f.blocks[b].insts[k] else { continue };
            if f.ty(dst) != IrTy::I32 {
                continue;
            }
            // The factor as a sum and difference of powers of two, the
            // smallest first: 60 is 64 - 4.
            let mut left = IrTy::I32.sext(by);
            let mut digits: Vec<(u32, bool)> = vec![];
            while left != 0 && digits.len() < 5 {
                let n = left.trailing_zeros();
                let minus = left >> n & 3 == 3;
                digits.push((n, minus));
                left += if minus { 1 } else { -1 } << n;
            }
            let Some(&(top, minus)) = digits.last().filter(|_| left == 0) else { continue };
            if minus || top > 31 || top * 9 + (digits.len() as u32 - 1) * 28 > MOST {
                continue;
            }
            let (mut new, mut so_far, mut place) = (vec![], x, top);
            let shift = |f: &mut Func, new: &mut Vec<Inst>, r: VReg, n: u32| {
                if n == 0 {
                    return r;
                }
                let t = f.new_vreg(IrTy::I32);
                new.push(Inst::Bin { op: BinOp::Shl, dst: t, a: Operand::Reg(r), b: Operand::Imm(n as i64) });
                t
            };
            for &(n, minus) in digits.iter().rev().skip(1) {
                let up = shift(f, &mut new, so_far, place - n);
                let t = f.new_vreg(IrTy::I32);
                new.push(Inst::Bin { op: if minus { BinOp::Sub } else { BinOp::Add }, dst: t, a: Operand::Reg(up), b: Operand::Reg(x) });
                (so_far, place) = (t, n);
            }
            so_far = shift(f, &mut new, so_far, place);
            match new.last_mut() {
                Some(Inst::Bin { dst: last, .. }) => *last = dst,
                _ => new.push(Inst::Mov { dst, src: Operand::Reg(so_far) }),
            }
            f.blocks[b].insts.splice(k..=k, new);
        }
    }
}

/// `(long)x * y`: the product of two words needs a quarter of the steps that
/// one of two longs does.
fn whole_products(f: &mut Func) {
    #[derive(Clone)]
    enum Word {
        /// The same number with a sign and without.
        Small(Operand),
        Byte(Operand),
        Signed(Operand),
        Unsigned(Operand),
        Long(Operand),
    }
    let from = Origin::of(f);
    let ones = Ones::of(f);
    let mut found = vec![];
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, i) in block.insts.iter().enumerate() {
            let Inst::Bin { op: BinOp::Mul, dst, a: x, b: y } = i else { continue };
            if f.ty(*dst) != IrTy::I32 {
                continue;
            }
            let word = |o: &Operand| -> Option<Word> {
                if let Some(v) = o.imm() {
                    let (s, u) = (IrTy::I32.sext(v), IrTy::I32.zext(v));
                    return match (u <= 0xffff, (-0x8000..0x8000).contains(&s)) {
                        (true, true) => Some(Word::Small(Operand::Imm(u))),
                        (true, false) => Some(Word::Unsigned(Operand::Imm(u))),
                        (false, true) => Some(Word::Signed(Operand::Imm(IrTy::I16.zext(s)))),
                        _ => None,
                    };
                }
                // (Its high word is known to be 0: the low one is cut from it.)
                let cut = || match ones.operand(o, IrTy::I32) {
                    0..=0xffff => Some(Word::Long(o.clone())),
                    _ => None,
                };
                let Some(made) = from.find(f, o, (b, k)) else { return cut() };
                match made {
                    Inst::Conv { kind: ConvKind::Zext, src, from: IrTy::I8, .. } => Some(Word::Byte(src.clone())),
                    Inst::Conv { kind: ConvKind::Sext | ConvKind::Zext, src, from: IrTy::I16, .. } if ones.operand(src, IrTy::I16) < 0x8000 => {
                        Some(Word::Small(src.clone()))
                    }
                    Inst::Conv { kind: ConvKind::Sext, src, from: IrTy::I16, .. } => Some(Word::Signed(src.clone())),
                    Inst::Conv { kind: ConvKind::Zext, src, from: IrTy::I16, .. } => Some(Word::Unsigned(src.clone())),
                    _ => cut(),
                }
            };
            let (Some(x), Some(y)) = (word(x), word(y)) else { continue };
            let is = |s: bool| [&x, &y].iter().any(|w| if s { matches!(w, Word::Signed(_)) } else { matches!(w, Word::Unsigned(_) | Word::Long(_)) });
            if !(is(true) && is(false)) {
                found.push((b, k, is(true), *dst, x.clone(), y.clone()));
            }
        }
    }
    for (b, k, signed, dst, x, y) in found.into_iter().rev() {
        let mut before = vec![];
        let mut word = |w: Word| match w {
            Word::Byte(o) => {
                let t = f.new_vreg(IrTy::I16);
                before.push(Inst::Conv { kind: ConvKind::Zext, dst: t, src: o, from: IrTy::I8 });
                Operand::Reg(t)
            }
            Word::Long(o) => {
                let t = f.new_vreg(IrTy::I16);
                before.push(Inst::Conv { kind: ConvKind::Trunc, dst: t, src: o, from: IrTy::I32 });
                Operand::Reg(t)
            }
            Word::Small(o) | Word::Signed(o) | Word::Unsigned(o) => o,
        };
        let (a, y) = (word(x), word(y));
        before.push(Inst::MulWide { signed, dst, a, b: y });
        f.blocks[b].insts.splice(k..=k, before);
    }
    crate::dce::dce(f);
}

/// `-x` and `~x` of long numbers take the words as any operation does.
fn negate_by_subtracting(f: &mut Func) {
    for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        let Inst::Un { op, dst, a } = i else { continue };
        if f.vregs[dst.0 as usize] == IrTy::I32 {
            let (op, a, b) = match op {
                UnOp::Neg => (BinOp::Sub, Operand::Imm(0), a.clone()),
                UnOp::Not => (BinOp::Xor, a.clone(), Operand::Imm(0xffff_ffff)),
            };
            *i = Inst::Bin { op, dst: *dst, a, b };
        }
    }
}

/// `x >> 16` is the high word of `x`, made long.
fn high_words(f: &mut Func) {
    for b in 0..f.blocks.len() {
        for k in (0..f.blocks[b].insts.len()).rev() {
            let Inst::Bin { op: op @ (BinOp::ShrU | BinOp::ShrS), dst, a: a @ Operand::Reg(_), b: Operand::Imm(16) } = &f.blocks[b].insts[k] else { continue };
            if f.ty(*dst) != IrTy::I32 {
                continue;
            }
            let (kind, dst, a) = (if *op == BinOp::ShrU { ConvKind::Zext } else { ConvKind::Sext }, *dst, a.clone());
            let t = f.new_vreg(IrTy::I16);
            let two =
                [Inst::Conv { kind: ConvKind::Part(16), dst: t, src: a, from: IrTy::I32 }, Inst::Conv { kind, dst, src: Operand::Reg(t), from: IrTy::I16 }];
            f.blocks[b].insts.splice(k..=k, two);
        }
    }
}

/// A long number and a word made long for that: the word is added as it is.
fn add_words(f: &mut Func) {
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::Bin { op: op @ (BinOp::Add | BinOp::Sub), dst, a, b: by } = &f.blocks[b].insts[k] else { continue };
            if f.ty(*dst) != IrTy::I32 {
                continue;
            }
            // Made long in this block, for this only, from what is the same still.
            let word = |o: &Operand| {
                let r = o.reg().filter(|r| uses[r.0 as usize] == 1)?;
                let at = f.blocks[b].insts[..k].iter().rposition(|i| i.def() == Some(r))?;
                let Inst::Conv { kind: kind @ (ConvKind::Zext | ConvKind::Sext), src, from: from @ (IrTy::I8 | IrTy::I16), .. } = &f.blocks[b].insts[at] else {
                    return None;
                };
                let same = *from == IrTy::I8 || f.blocks[b].insts[at..k].iter().all(|i| i.def().is_none() || i.def() != src.reg());
                same.then(|| (at, *kind, src.clone(), *from))
            };
            let Some((to, (at, kind, src, from))) = word(by).map(|w| (a, w)).or_else(|| if *op == BinOp::Add { word(a).map(|w| (by, w)) } else { None }) else {
                continue;
            };
            let (minus, dst, to) = (*op == BinOp::Sub, *dst, to.clone());
            let mut word = src.clone();
            if from == IrTy::I8 {
                let t = f.new_vreg(IrTy::I16);
                f.blocks[b].insts[at] = Inst::Conv { kind, dst: t, src, from };
                word = Operand::Reg(t);
            }
            // (A byte without a sign is a word without one.)
            f.blocks[b].insts[k] = Inst::AddWord { minus, signed: kind == ConvKind::Sext, dst, a: to, b: word };
        }
    }
}

/// `a - a / b * b` is the remainder, which the division gives along with the
/// quotient.
fn remainders(f: &mut Func) {
    let from = Origin::of(f);
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::Bin { op: BinOp::Sub, dst, a, b: product @ Operand::Reg(_) } = &f.blocks[b].insts[k] else { continue };
            let Some(Inst::Bin { op: BinOp::Mul, a: q, b: by, .. }) = from.find(f, product, (b, k)) else { continue };
            let Some(Inst::Bin { op: op @ (BinOp::DivU | BinOp::DivS), a: a2, b: by2, dst: quotient }) = from.find(f, q, (b, k)) else { continue };
            // (Only next to the division it costs nothing.)
            let here = f.blocks[b].insts[..k].iter().any(|i| i.def() == Some(*quotient));
            if here && a2 == a && by2 == by && f.ty(*quotient) == f.ty(*dst) {
                let op = if *op == BinOp::DivU { BinOp::RemU } else { BinOp::RemS };
                f.blocks[b].insts[k] = Inst::Bin { op, dst: *dst, a: a.clone(), b: by.clone() };
            }
        }
    }
}

/// Puts `a % b` next to `a / b`: the code for both is one division.
fn pair_divisions(f: &mut Func) {
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let insts = &f.blocks[b].insts;
            let Inst::Bin { op, dst, a, b: by } = &insts[k] else { continue };
            let other = match op {
                BinOp::DivU => BinOp::RemU,
                BinOp::RemU => BinOp::DivU,
                BinOp::DivS => BinOp::RemS,
                BinOp::RemS => BinOp::DivS,
                _ => continue,
            };
            let mut n = k + 1;
            let is = |i: &Inst| matches!(i, Inst::Bin { op, a: a2, b: by2, dst: d } if (*op, a2, by2, f.ty(*d)) == (other, a, by, f.ty(*dst)));
            let changes = |i: &Inst| i.def().is_some_and(|d| [a.reg(), by.reg()].contains(&Some(d)));
            if changes(&insts[k]) {
                continue;
            }
            while n < insts.len() && !is(&insts[n]) && !changes(&insts[n]) {
                n += 1;
            }
            let Some(d) = insts.get(n).filter(|i| is(i)).and_then(|i| i.def()) else { continue };
            if d != *dst && insts[k + 1..n].iter().all(|i| i.def() != Some(d) && !i.uses().contains(&d)) {
                f.blocks[b].insts[k + 1..=n].rotate_right(1);
            }
        }
    }
}

/// Of a whole product with one use, its bits 8 to 23, no more is made.
fn middle_products(f: &mut Func) {
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let defs = def_counts(f);
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::MulWide { dst: whole, .. } = f.blocks[b].insts[k] else { continue };
            if uses[whole.0 as usize] != 1 || defs[whole.0 as usize] != 1 {
                continue;
            }
            let part = f.blocks[b].insts[k + 1..]
                .iter()
                .position(|i| matches!(i, Inst::Conv { kind: ConvKind::Part(8), src: Operand::Reg(r), dst, .. } if *r == whole && f.ty(*dst) == IrTy::I16));
            let Some(at) = part.map(|n| k + 1 + n) else { continue };
            let Some(to) = f.blocks[b].insts[at].def() else { continue };
            // (`to` may be in use until there.)
            let middle = if at == k + 1 { to } else { f.new_vreg(IrTy::I16) };
            f.blocks[b].insts[at] = Inst::Mov { dst: to, src: Operand::Reg(middle) };
            if let Inst::MulWide { dst, .. } = &mut f.blocks[b].insts[k] {
                *dst = middle;
            }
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
