//! Simplification by what is known of a value's bits, and by which of them
//! anything looks at.
//!
//! The 65816 has no signed shift, no shift by more than one place, and needs
//! an extra instruction or two for each signed comparison. C makes integers
//! of bytes, so most of these are asked for on values that cannot be
//! negative: `n / 4` on a `u8` is a signed division.

use crate::copy::{def_counts, dominates, dominators};
use loomcc_ir::*;

/// All ones up to the highest one of `v`.
fn fill(v: u64) -> u64 {
    if v == 0 {
        0
    } else {
        u64::MAX >> v.leading_zeros()
    }
}

/// All ones from the lowest one of `v`.
fn above(v: u64) -> u64 {
    if v == 0 {
        0
    } else {
        u64::MAX << v.trailing_zeros()
    }
}

fn sign(t: IrTy) -> u64 {
    1 << (t.bits() - 1)
}

/// For each register the bits that may be one, over all its definitions.
pub struct Ones {
    bits: Vec<u64>,
    /// Counters hold less than that until they are stepped.
    counters: Vec<crate::count::Bound>,
}

impl Ones {
    pub fn of(f: &Func) -> Ones {
        let mut o = Ones { bits: vec![0; f.vregs.len()], counters: crate::count::bounds(f) };
        for r in f.param_regs.iter().flatten().chain(&f.sret_reg) {
            o.bits[r.0 as usize] = f.ty(*r).mask();
        }
        let mut most = vec![u64::MAX; f.vregs.len()];
        loop {
            for c in &o.counters {
                let limit = c.limit.map_or(0, |(r, ..)| o.bits[r.0 as usize]);
                most[c.reg.0 as usize] = fill(c.limited(limit, f.ty(c.reg).mask()).0);
            }
            let mut changed = false;
            for (b, block) in f.blocks.iter().enumerate() {
                for (k, i) in block.insts.iter().enumerate() {
                    if let Some(d) = i.def() {
                        let v = o.bits[d.0 as usize] | o.result(f, i, f.ty(d), (b, k)) & most[d.0 as usize];
                        changed |= v != o.bits[d.0 as usize];
                        o.bits[d.0 as usize] = v;
                    }
                }
            }
            if !changed {
                return o;
            }
        }
    }

    /// The bits of an operand of type `t`; as a number, no less than its value.
    pub fn operand(&self, o: &Operand, t: IrTy) -> u64 {
        match o {
            Operand::Reg(r) => self.bits[r.0 as usize] & t.mask(),
            Operand::Imm(v) => t.zext(*v) as u64,
            _ => t.mask(),
        }
    }

    /// The same where instruction k of block b reads it.
    pub fn operand_at(&self, o: &Operand, t: IrTy, (b, k): (usize, usize)) -> u64 {
        let all = self.operand(o, t);
        let before = |c: &&crate::count::Bound| o.reg() == Some(c.reg) && c.body.contains(&b) && !(b == c.step.0 && k > c.step.1);
        let inside = |c: &crate::count::Bound| c.limited(c.limit.map_or(0, |(r, ..)| self.bits[r.0 as usize]), t.mask()).1;
        self.counters.iter().filter(before).fold(all, |v, c| v & fill(inside(c)))
    }

    /// The least that a register holds there.
    pub fn least_at(&self, r: VReg, (b, k): (usize, usize)) -> u64 {
        let before = |c: &&crate::count::Bound| r == c.reg && c.body.contains(&b) && !(b == c.step.0 && k > c.step.1);
        self.counters.iter().filter(before).map(|c| c.least).max().unwrap_or(0)
    }

    pub fn positive(&self, o: &Operand, t: IrTy) -> bool {
        self.operand(o, t) & sign(t) == 0
    }

    pub fn result(&self, f: &Func, i: &Inst, t: IrTy, at: (usize, usize)) -> u64 {
        let m = t.mask();
        match i {
            Inst::Mov { src, .. } => self.operand_at(src, t, at),
            Inst::Cmp { .. } => 1,
            Inst::Conv { kind, src, from, .. } => {
                let p = self.operand_at(src, f.op_ty(src, *from), at) & from.mask();
                match kind {
                    ConvKind::Sext if p & sign(*from) != 0 => m & (p | !from.mask()),
                    ConvKind::Any => m & (p | !from.mask()),
                    ConvKind::Swap => (p as u16).swap_bytes() as u64,
                    ConvKind::Part(n) => (p >> n) & m,
                    _ => p & m,
                }
            }
            Inst::Bin { op, a, b, .. } if t != IrTy::Ptr => {
                let (p, q) = (self.operand_at(a, t, at), self.operand_at(b, t, at));
                let k = b.imm().map(|v| t.zext(v) as u64);
                let plus = p & sign(t) == 0;
                match (op, k) {
                    (BinOp::And, _) => p & q,
                    (BinOp::Or | BinOp::Xor, _) => p | q,
                    (BinOp::Add, _) => above(p | q) & if p + q <= m { fill(p + q) } else { m },
                    // (Nothing larger than the constant that it is taken from.)
                    (BinOp::Sub, _) if a.imm().is_some_and(|c| q <= t.zext(c) as u64) => above(p | q) & fill(p),
                    (BinOp::Sub, _) => above(p | q) & m,
                    (BinOp::Mul, _) => match p.checked_mul(q) {
                        Some(0) => 0,
                        Some(x) if x <= m => fill(x) & (u64::MAX << (p.trailing_zeros() + q.trailing_zeros())),
                        _ => m & (u64::MAX.checked_shl(p.trailing_zeros() + q.trailing_zeros()).unwrap_or(0)),
                    },
                    (BinOp::Shl, Some(k)) if k < 32 => (p << k) & m,
                    (BinOp::Shl, None) => above(p) & m,
                    (BinOp::ShrU, Some(k)) if k < 32 => p >> k,
                    (BinOp::ShrS, Some(k)) if k < 32 && plus => p >> k,
                    (BinOp::ShrS, Some(k)) if k < t.bits() as u64 => (p >> k) | (m & !(m >> k)),
                    (BinOp::ShrU, None) => fill(p),
                    (BinOp::ShrS, None) if plus => fill(p),
                    (BinOp::DivU, Some(k)) if k > 0 => fill(p / k),
                    (BinOp::DivS, Some(k)) if k > 0 && plus && k & sign(t) == 0 => fill(p / k),
                    (BinOp::RemU, Some(k)) if k > 0 => fill(p.min(k - 1)),
                    (BinOp::RemS, Some(k)) if k > 0 && plus && k & sign(t) == 0 => fill(p.min(k - 1)),
                    // Dividing by zero gives what the hardware gives.
                    _ => m,
                }
            }
            _ => m,
        }
    }
}

/// For each register the bits that change anything when they change.
fn demanded(f: &Func) -> Vec<u64> {
    let mut want = vec![0u64; f.vregs.len()];
    let need = |want: &mut Vec<u64>, o: &Operand, bits: u64| -> bool {
        let Operand::Reg(r) = o else { return false };
        let w = &mut want[r.0 as usize];
        let new = *w | (bits & f.ty(*r).mask());
        std::mem::replace(w, new) != new
    };
    let all = u64::MAX;
    for b in &f.blocks {
        match &b.term {
            Term::BrCmp { ty, a, b, .. } => {
                need(&mut want, a, ty.mask());
                need(&mut want, b, ty.mask());
            }
            Term::Switch { val, ty, .. } => {
                need(&mut want, val, ty.mask());
            }
            t => t.uses().iter().for_each(|r| {
                need(&mut want, &Operand::Reg(*r), all);
            }),
        }
    }
    loop {
        let mut changed = false;
        for i in f.blocks.iter().rev().flat_map(|b| b.insts.iter().rev()) {
            let d = i.def().map_or(all, |d| want[d.0 as usize]);
            let m = i.def().map_or(all, |d| f.ty(d).mask());
            let mut n = |o: &Operand, bits: u64| changed |= need(&mut want, o, bits);
            match i {
                Inst::Mov { src, .. } => n(src, d),
                Inst::Un { op: UnOp::Not, a, .. } => n(a, d),
                Inst::Un { op: UnOp::Neg, a, .. } => n(a, fill(d)),
                Inst::Conv { kind: ConvKind::Part(k), src, .. } => n(src, d << k),
                Inst::Conv { kind: ConvKind::Swap, src, .. } => n(src, (d as u16).swap_bytes() as u64),
                Inst::Conv { kind, src, from, .. } => {
                    let above = *kind == ConvKind::Sext && d & !from.mask() != 0;
                    n(src, d & from.mask() | if above { sign(*from) } else { 0 });
                }
                Inst::Cmp { ty, a, b, .. } => {
                    n(a, ty.mask());
                    n(b, ty.mask());
                }
                Inst::Bin { op, a, b, dst } if f.ty(*dst) != IrTy::Ptr => {
                    let k = b.imm().map(|v| f.ty(*dst).zext(v) as u64);
                    match (op, k) {
                        (BinOp::And, Some(k)) => n(a, d & k),
                        (BinOp::Or, Some(k)) => n(a, d & !k),
                        (BinOp::And | BinOp::Or | BinOp::Xor, _) => {
                            n(a, d);
                            n(b, d);
                        }
                        (BinOp::Add | BinOp::Sub | BinOp::Mul, _) => {
                            n(a, fill(d));
                            n(b, fill(d));
                        }
                        (BinOp::Shl, Some(k)) if k < 32 => n(a, d >> k),
                        (BinOp::ShrU, Some(k)) if k < 32 => n(a, (d << k) & m),
                        (BinOp::ShrS, Some(k)) if k < 32 => n(a, (d << k) & m | if d & !(m >> k) != 0 { sign(f.ty(*dst)) } else { 0 }),
                        _ => {
                            n(a, all);
                            n(b, all);
                        }
                    }
                }
                Inst::Store { addr, src, ty, .. } => {
                    n(src, ty.mask());
                    addr.regs().iter().for_each(|r| n(&Operand::Reg(*r), all));
                }
                _ => i.uses().iter().for_each(|r| n(&Operand::Reg(*r), all)),
            }
        }
        if !changed {
            return want;
        }
    }
}

/// Drops operations on bits that nothing looks at.
fn by_demand(f: &mut Func) -> bool {
    let want = demanded(f);
    let mut did = false;
    let tys = f.vregs.clone();
    for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        // Copies of the sign that nothing looks at.
        if let Inst::Conv { kind: k @ ConvKind::Sext, dst, from, .. } = i {
            if want[dst.0 as usize] & !from.mask() == 0 && tys[dst.0 as usize] != IrTy::Ptr {
                *k = ConvKind::Zext;
                did = true;
            }
            continue;
        }
        let Inst::Bin { op, dst, a, b: Operand::Imm(k) } = i else { continue };
        let t = tys[dst.0 as usize];
        if t == IrTy::Ptr {
            continue;
        }
        let (d, m, k) = (want[dst.0 as usize], t.mask(), t.zext(*k) as u64);
        match op {
            BinOp::And if d & !k == 0 => *i = Inst::Mov { dst: *dst, src: a.clone() },
            BinOp::Or | BinOp::Xor if d & k == 0 => *i = Inst::Mov { dst: *dst, src: a.clone() },
            BinOp::Add | BinOp::Sub if fill(d) & k == 0 => *i = Inst::Mov { dst: *dst, src: a.clone() },
            // The bits shifted in are not looked at.
            BinOp::ShrS if k < t.bits() as u64 && d & !(m >> k) == 0 => *op = BinOp::ShrU,
            _ => continue,
        }
        did = true;
    }
    did
}

/// Finds how an operand was made, where that is the same at its use.
pub struct Origin {
    at: Vec<Option<(usize, usize)>>,
    once: Vec<bool>,
    idom: Vec<Option<usize>>,
}

impl Origin {
    pub fn of(f: &Func) -> Origin {
        let once = def_counts(f).iter().map(|&n| n == 1).collect();
        let mut at = vec![None; f.vregs.len()];
        for (b, block) in f.blocks.iter().enumerate() {
            for (k, i) in block.insts.iter().enumerate() {
                if let Some(d) = i.def() {
                    at[d.0 as usize] = Some((b, k));
                }
            }
        }
        Origin { at, once, idom: dominators(f) }
    }

    /// The instruction that made `o`, if it comes before (b, k) on every way
    /// there and what it read is unchanged: with one definition each, or
    /// with none in between in the same block.
    pub fn find<'a>(&self, f: &'a Func, o: &Operand, (b, k): (usize, usize)) -> Option<&'a Inst> {
        let r = o.reg()?;
        let (db, dk) = self.at[r.0 as usize].filter(|_| self.once[r.0 as usize])?;
        let before = if db == b { dk < k } else { dominates(&self.idom, db, b) };
        let i = &f.blocks[db].insts[dk];
        let still = |u: &VReg| self.once[u.0 as usize] || db == b && k - dk < 100 && f.blocks[b].insts[dk..k].iter().all(|x| x.def() != Some(*u));
        (before && i.uses().iter().all(still)).then_some(i)
    }
}

fn unsigned(cc: Cond) -> Cond {
    match cc {
        Cond::LtS => Cond::LtU,
        Cond::LeS => Cond::LeU,
        Cond::GtS => Cond::GtU,
        Cond::GeS => Cond::GeU,
        c => c,
    }
}

enum Compared {
    Known(bool),
    As(Cond, Operand, Operand),
}

/// A comparison in its cheapest form.
fn compare(ones: &Ones, cc: Cond, ty: IrTy, a: &Operand, b: &Operand) -> Option<Compared> {
    if ty == IrTy::Ptr {
        return None;
    }
    if a.imm().is_some() && b.imm().is_none() {
        return Some(Compared::As(cc.swap(), b.clone(), a.clone()));
    }
    if cc.is_signed() && ones.positive(a, ty) && ones.positive(b, ty) {
        return Some(Compared::As(unsigned(cc), a.clone(), b.clone()));
    }
    let k = ty.zext(b.imm()?);
    let most = ones.operand(a, ty) as i64;
    let known = match cc {
        Cond::Eq if k & !most != 0 => Some(false),
        Cond::Ne if k & !most != 0 => Some(true),
        Cond::LtU if most < k => Some(true),
        Cond::GeU if most < k => Some(false),
        Cond::LeU if most <= k => Some(true),
        Cond::GtU if most <= k => Some(false),
        Cond::LtU if k == 0 => Some(false),
        Cond::GeU if k == 0 => Some(true),
        _ => None,
    };
    if let Some(v) = known {
        return Some(Compared::Known(v));
    }
    // `cmp` leaves "greater or equal" in the carry.
    let top = if cc.is_signed() { ty.mask() as i64 >> 1 } else { ty.mask() as i64 };
    let next = Operand::Imm(ty.zext(k + 1));
    let with = |c| Some(Compared::As(c, a.clone(), next.clone()));
    match cc {
        Cond::GtU if k != top && k != 0 => with(Cond::GeU),
        Cond::LeU if k != top && k != 0 => with(Cond::LtU),
        Cond::GtS if k != top && k + 1 != 0 && k != 0 => with(Cond::GeS),
        Cond::LeS if k != top && k != 0 => with(Cond::LtS),
        _ => None,
    }
}

/// Is it zero, asked of what `a` was made from: a comparison with zero, a bit
/// flipped, a shift that lost nothing.
fn compare_source(f: &Func, ones: &Ones, from: &Origin, cc: Cond, a: &Operand, b: &Operand, at: (usize, usize)) -> Option<(Cond, IrTy, Operand)> {
    if !matches!(cc, Cond::Eq | Cond::Ne) || b.imm() != Some(0) {
        return None;
    }
    match from.find(f, a, at)? {
        Inst::Cmp { cc: c @ (Cond::Eq | Cond::Ne), ty: ty @ (IrTy::I8 | IrTy::I16), a: x, b: y, .. } if y.imm().is_some_and(|v| ty.zext(v) == 0) => {
            Some((if cc == Cond::Ne { *c } else { c.negate() }, *ty, x.clone()))
        }
        Inst::Bin { op: BinOp::Xor, dst, a: x, b: Operand::Imm(1) } if ones.operand(x, f.ty(*dst)) == 1 => Some((cc.negate(), f.ty(*dst), x.clone())),
        Inst::Bin { op: BinOp::ShrU, dst, a: x, b: Operand::Imm(k) } if (1..16).contains(k) && f.ty(*dst) == IrTy::I16 => {
            (ones.operand(x, IrTy::I16).trailing_zeros() as i64 >= *k).then(|| (cc, IrTy::I16, x.clone()))
        }
        // A byte cut from a word that holds no more.
        Inst::Conv { kind: ConvKind::Trunc, dst, src: x, from: IrTy::I16 } if f.ty(*dst) == IrTy::I8 && ones.operand(x, IrTy::I16) <= 0xff => {
            Some((cc, IrTy::I16, x.clone()))
        }
        // The highest bit is the sign.
        Inst::Bin { op: BinOp::And, dst, a: x, b: Operand::Imm(k) } if f.ty(*dst) == IrTy::I16 && k & 0xffff == 0x8000 => {
            Some((if cc == Cond::Ne { Cond::LtS } else { Cond::GeS }, IrTy::I16, x.clone()))
        }
        _ => None,
    }
}

fn rewrite(f: &Func, ones: &Ones, from: &Origin, at: (usize, usize)) -> Option<Inst> {
    let i = &f.blocks[at.0].insts[at.1];
    let made = |o: &Operand| from.find(f, o, at);
    match i {
        Inst::Bin { op, dst, a, b: Operand::Imm(k) } if f.ty(*dst) != IrTy::Ptr => {
            let (dst, t) = (*dst, f.ty(*dst));
            let (m, bits) = (t.mask() as i64, t.bits() as i64);
            let (k, p) = (t.zext(*k), ones.operand_at(a, t, at) as i64);
            let bin = |op, a: &Operand, k: i64| Some(Inst::Bin { op, dst, a: a.clone(), b: Operand::Imm(t.zext(k)) });
            let same = |a: &Operand| Some(Inst::Mov { dst, src: a.clone() });
            let inner = match made(a) {
                Some(Inst::Bin { op, a, b: Operand::Imm(j), .. }) => Some((*op, a, t.zext(*j))),
                _ => None,
            };
            match (op, inner) {
                (BinOp::And, _) if p & !k == 0 => same(a),
                (BinOp::And, _) if p & k == 0 => same(&Operand::Imm(0)),
                (BinOp::And, Some((BinOp::And, y, j))) => bin(BinOp::And, y, k & j),
                (BinOp::And, Some((BinOp::Or | BinOp::Xor, y, j))) if j & k == 0 => bin(BinOp::And, y, k),
                (BinOp::Shl, Some((BinOp::ShrU | BinOp::ShrS, y, j))) if j == k && k < bits => bin(BinOp::And, y, m << k),
                (BinOp::Shl, Some((BinOp::Shl, y, j))) if j < bits && k < bits => match j + k < bits {
                    true => bin(BinOp::Shl, y, j + k),
                    false => same(&Operand::Imm(0)),
                },
                // (The bits that the first shift would have lost are zero.)
                (BinOp::Shl, Some((BinOp::ShrU, y, j))) if j < bits && k < bits && ones.operand(y, t).trailing_zeros() as i64 >= j => match j > k {
                    true => bin(BinOp::ShrU, y, j - k),
                    false => bin(BinOp::Shl, y, k - j),
                },
                (BinOp::ShrU, _) if k < bits && p >> k == 0 => same(&Operand::Imm(0)),
                (BinOp::ShrU, Some((BinOp::Shl, y, j))) if j == k && k < bits => bin(BinOp::And, y, m >> k),
                (BinOp::ShrU, Some((BinOp::ShrU, y, j))) if j + k < bits => bin(BinOp::ShrU, y, j + k),
                (BinOp::ShrS, _) if ones.positive(a, t) => bin(BinOp::ShrU, a, k),
                (BinOp::ShrS, Some((BinOp::ShrS, y, j))) if j < bits && k < bits => bin(BinOp::ShrS, y, (j + k).min(bits - 1)),
                (BinOp::Add, Some((BinOp::Add, y, j))) => bin(BinOp::Add, y, j + k),
                (BinOp::Add, Some((BinOp::Sub, y, j))) => bin(BinOp::Add, y, k - j),
                (BinOp::Sub, Some((BinOp::Sub, y, j))) => bin(BinOp::Sub, y, j + k),
                (BinOp::Sub, Some((BinOp::Add, y, j))) => bin(BinOp::Add, y, j - k),
                (BinOp::Xor, Some((BinOp::Xor, y, j))) => bin(BinOp::Xor, y, j ^ k),
                (BinOp::DivS | BinOp::RemS, _) if ones.positive(a, t) && k != 0 && k <= m >> 1 => {
                    bin(if *op == BinOp::DivS { BinOp::DivU } else { BinOp::RemU }, a, k)
                }
                (BinOp::DivU, _) if k != 0 && k & (k - 1) == 0 => bin(BinOp::ShrU, a, k.trailing_zeros() as i64),
                (BinOp::RemU, _) if k != 0 && k & (k - 1) == 0 => bin(BinOp::And, a, k - 1),
                (BinOp::DivU, _) if p < k => same(&Operand::Imm(0)),
                (BinOp::RemU, _) if p < k => same(a),
                _ => None,
            }
        }
        Inst::Bin { op: op @ (BinOp::DivS | BinOp::RemS | BinOp::ShrS), dst, a, b } if b.imm().is_none() => {
            let t = f.ty(*dst);
            let ok = ones.positive(a, t) && (*op == BinOp::ShrS || ones.positive(b, t));
            let op = match op {
                BinOp::DivS => BinOp::DivU,
                BinOp::RemS => BinOp::RemU,
                _ => BinOp::ShrU,
            };
            ok.then(|| Inst::Bin { op, dst: *dst, a: a.clone(), b: b.clone() })
        }
        Inst::Conv { kind, dst, src, from: w } => {
            let t = f.ty(*dst);
            let conv = |kind, src: &Operand, from| Some(Inst::Conv { kind, dst: *dst, src: src.clone(), from });
            match (kind, made(src)) {
                // The low word of a 32-bit shift.
                (ConvKind::Trunc | ConvKind::Part(_), Some(Inst::Bin { op: BinOp::ShrU | BinOp::ShrS, a, b: Operand::Imm(k), .. })) => {
                    let n = *k + if let ConvKind::Part(n) = kind { *n as i64 } else { 0 };
                    ((*w, t) == (IrTy::I32, IrTy::I16) && (1..=16).contains(&n)).then(|| Inst::Conv {
                        kind: ConvKind::Part(n as u8),
                        dst: *dst,
                        src: a.clone(),
                        from: *w,
                    })
                }
                (ConvKind::Part(n), Some(Inst::Conv { kind: k2 @ (ConvKind::Zext | ConvKind::Sext), src: s, from: IrTy::I16, .. })) => {
                    let (op, n) = if *k2 == ConvKind::Zext { (BinOp::ShrU, *n as i64) } else { (BinOp::ShrS, (*n as i64).min(15)) };
                    Some(Inst::Bin { op, dst: *dst, a: s.clone(), b: Operand::Imm(n) })
                }
                (ConvKind::Trunc, Some(Inst::Conv { kind: k2 @ (ConvKind::Zext | ConvKind::Sext), src: s, from: v, .. })) => match v.bits().cmp(&t.bits()) {
                    std::cmp::Ordering::Equal => Some(Inst::Mov { dst: *dst, src: s.clone() }),
                    std::cmp::Ordering::Greater => conv(ConvKind::Trunc, s, *v),
                    std::cmp::Ordering::Less => conv(*k2, s, *v),
                },
                (ConvKind::Zext | ConvKind::Sext, Some(Inst::Conv { kind: ConvKind::Zext, src: s, from: v, .. })) if v != w => conv(ConvKind::Zext, s, *v),
                (ConvKind::Sext, Some(Inst::Conv { kind: ConvKind::Sext, src: s, from: v, .. })) if v != w => conv(ConvKind::Sext, s, *v),
                (ConvKind::Zext, Some(Inst::Conv { kind: ConvKind::Trunc, src: s @ Operand::Reg(r), .. })) if f.ty(*r) == t => {
                    Some(Inst::Bin { op: BinOp::And, dst: *dst, a: s.clone(), b: Operand::Imm(w.mask() as i64) })
                }
                (ConvKind::Sext, _) if src.imm().is_none() && ones.positive(src, *w) => conv(ConvKind::Zext, src, *w),
                _ => None,
            }
        }
        Inst::Cmp { cc, ty, dst, a, b } => {
            match compare(ones, *cc, *ty, a, b) {
                Some(Compared::Known(v)) => return Some(Inst::Mov { dst: *dst, src: Operand::Imm(v as i64) }),
                Some(Compared::As(cc, a, b)) => return Some(Inst::Cmp { cc, ty: *ty, dst: *dst, a, b }),
                None => {}
            }
            if let Some((cc, ty, a)) = compare_source(f, ones, from, *cc, a, b, at) {
                return Some(Inst::Cmp { cc, ty, dst: *dst, a, b: Operand::Imm(0) });
            }
            // One bit at most: it is the answer, or its opposite.
            let whole = b.imm() == Some(0) && *ty == IrTy::I16 && f.ty(*dst) == IrTy::I16;
            let (bit, op) = (ones.operand(a, *ty), |op, k| Some(Inst::Bin { op, dst: *dst, a: a.clone(), b: Operand::Imm(k) }));
            match cc {
                Cond::Ne if whole && bit == 1 => Some(Inst::Mov { dst: *dst, src: a.clone() }),
                Cond::Eq if whole && bit == 1 => op(BinOp::Xor, 1),
                Cond::Ne if whole && bit.is_power_of_two() && bit <= 16 => op(BinOp::ShrU, bit.trailing_zeros() as i64),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A pointer loaded to become a long number is loaded as one: they look alike.
fn whole_pointers(f: &mut Func, defs: &[u32]) {
    let uses = uses(f);
    let mut loaded = std::collections::HashSet::new();
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        if let Inst::Load { dst, volatile: false, .. } = i {
            if f.ty(*dst) == IrTy::Ptr && defs[dst.0 as usize] == 1 && uses[dst.0 as usize] == 1 {
                loaded.insert(*dst);
            }
        }
    }
    let mut long = vec![];
    for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if let Inst::Conv { kind: ConvKind::Zext, dst, src: Operand::Reg(r), from: IrTy::Ptr } = i {
            if loaded.contains(r) {
                long.push(*r);
                *i = Inst::Mov { dst: *dst, src: Operand::Reg(*r) };
            }
        }
    }
    long.iter().for_each(|r| f.vregs[r.0 as usize] = IrTy::I32);
    // And one stored as a long number is stored as it is.
    let from = Origin::of(f);
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::Store { src, .. } = &f.blocks[b].insts[k] else { continue };
            let Some(Inst::Conv { kind: ConvKind::Zext, src: p @ Operand::Reg(_), from: IrTy::Ptr, .. }) = from.find(f, src, (b, k)) else { continue };
            let (p, whole) = (p.clone(), src.reg().is_some_and(|r| f.ty(r) == IrTy::I32));
            if let (true, Inst::Store { src, ty, .. }) = (whole, &mut f.blocks[b].insts[k]) {
                (*src, *ty) = (p, IrTy::Ptr);
            }
        }
    }
}

/// Hardware registers by number, `*(char *)(0x4300 + channel * 16)`: an
/// address with an index, if the sum stays in the bank.
pub fn registers(f: &mut Func) -> bool {
    let (ones, from) = (Ones::of(f), Origin::of(f));
    let mut found = vec![];
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, i) in block.insts.iter().enumerate() {
            let (Inst::Load { addr, .. } | Inst::Store { addr, .. }) = i else { continue };
            let Addr { base: Base::Reg(p), index: None, offset, .. } = addr else { continue };
            let Some(Inst::Conv { kind: ConvKind::Zext, src: sum, from: IrTy::I16, .. }) = from.find(f, &Operand::Reg(*p), (b, k)) else { continue };
            let Some(Inst::Bin { op: BinOp::Add, a, b: with, .. }) = from.find(f, sum, (b, k)) else { continue };
            let (Operand::Reg(x), Operand::Imm(at)) = (if a.imm().is_some() { (with, a) } else { (a, with) }) else { continue };
            let (at, most) = (IrTy::I16.zext(*at), ones.operand(&Operand::Reg(*x), IrTy::I16) as i64);
            if f.ty(*p) == IrTy::Ptr && (0..0x100).contains(offset) && at + most + offset < 0xfff0 {
                found.push((b, k, at as u32, *x));
            }
        }
    }
    for &(b, k, at, x) in &found {
        if let Inst::Load { addr, .. } | Inst::Store { addr, .. } = &mut f.blocks[b].insts[k] {
            (addr.base, addr.index) = (Base::Abs(at), Some((x, 1)));
        }
    }
    !found.is_empty()
}

/// Does with 16 bits what only 16 bits are used of: the word cut from a
/// 32-bit sum is the sum of the words.
pub fn narrow_words(f: &mut Func) -> bool {
    let defs = def_counts(f);
    whole_pointers(f, &defs);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let mut cuts = std::collections::HashMap::new();
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        if let Inst::Conv { kind: k @ (ConvKind::Trunc | ConvKind::Part(8 | 16)), dst, src: Operand::Reg(r), from: IrTy::I32 | IrTy::Ptr } = i {
            if uses[r.0 as usize] == 1 && defs[r.0 as usize] == 1 && matches!(f.ty(*dst), IrTy::I8 | IrTy::I16) {
                cuts.insert(*r, *k);
            }
        }
    }
    let mut word = std::collections::HashMap::new();
    for b in 0..f.blocks.len() {
        let mut out = Vec::with_capacity(f.blocks[b].insts.len());
        for i in std::mem::take(&mut f.blocks[b].insts) {
            let cut = i.def().and_then(|d| Some((d, *cuts.get(&d)?))).filter(|(d, _)| f.ty(*d) == IrTy::I32 || matches!(i, Inst::Load { .. }));
            let low = |f: &mut Func, out: &mut Vec<Inst>, o: &Operand| match o {
                Operand::Imm(v) => Operand::Imm(IrTy::I16.zext(*v)),
                o => {
                    let r = f.new_vreg(IrTy::I16);
                    out.push(Inst::Conv { kind: ConvKind::Trunc, dst: r, src: o.clone(), from: IrTy::I32 });
                    Operand::Reg(r)
                }
            };
            let (d, new) = match (&i, cut) {
                (Inst::Load { addr, volatile: false, .. }, Some((d, k))) => {
                    let r = f.new_vreg(IrTy::I16);
                    let by = if let ConvKind::Part(n) = k { n as i64 / 8 } else { 0 };
                    (d, Inst::Load { dst: r, addr: Addr { offset: addr.offset + by, ..addr.clone() }, volatile: false })
                }
                (Inst::Bin { op, a, b, .. }, Some((d, ConvKind::Trunc))) if op.low_bits() && *op != BinOp::Shl => {
                    let (a, b) = (low(f, &mut out, a), low(f, &mut out, b));
                    (d, Inst::Bin { op: *op, dst: f.new_vreg(IrTy::I16), a, b })
                }
                (Inst::Bin { op: BinOp::Shl, a, b: n @ Operand::Imm(_), .. }, Some((d, ConvKind::Trunc))) => {
                    let a = low(f, &mut out, a);
                    (d, Inst::Bin { op: BinOp::Shl, dst: f.new_vreg(IrTy::I16), a, b: n.clone() })
                }
                (Inst::Bin { op: BinOp::ShrU | BinOp::ShrS, a, b: Operand::Imm(n @ 1..=16), .. }, Some((d, ConvKind::Trunc))) => {
                    (d, Inst::Conv { kind: ConvKind::Part(*n as u8), dst: f.new_vreg(IrTy::I16), src: a.clone(), from: IrTy::I32 })
                }
                (Inst::Un { op, a, .. }, Some((d, ConvKind::Trunc))) => {
                    let a = low(f, &mut out, a);
                    (d, Inst::Un { op: *op, dst: f.new_vreg(IrTy::I16), a })
                }
                _ => {
                    out.push(i);
                    continue;
                }
            };
            word.insert(d, new.def().unwrap());
            out.push(new);
        }
        f.blocks[b].insts = out;
    }
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            if let Inst::Conv { dst, src: Operand::Reg(r), from: IrTy::I32 | IrTy::Ptr, .. } = &f.blocks[b].insts[k] {
                if let Some(w) = word.get(r) {
                    let (dst, src) = (*dst, Operand::Reg(*w));
                    f.blocks[b].insts[k] = match f.ty(dst) {
                        IrTy::I16 => Inst::Mov { dst, src },
                        _ => Inst::Conv { kind: ConvKind::Trunc, dst, src, from: IrTy::I16 },
                    };
                }
            }
        }
    }
    !word.is_empty()
}

fn uses(f: &Func) -> Vec<u32> {
    let mut n = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| n[r.0 as usize] += 1);
    n
}

/// Fields of a few bits. `x << 3 >> 5` is one shift by the difference and a
/// mask; and what is added to a field and put back, `(x >> 3 & 7) + 1 << 3`,
/// is added to it where it is: the bits below it are 0 or masked, and give
/// no carry.
pub fn fields(f: &mut Func) -> bool {
    let from = Origin::of(f);
    let mut found = vec![];
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, i) in block.insts.iter().enumerate() {
            let Inst::Bin { op, dst, a, b: Operand::Imm(n @ 1..=15) } = i else { continue };
            if f.ty(*dst) != IrTy::I16 {
                continue;
            }
            let made = |o: &Operand| match from.find(f, o, (b, k)) {
                Some(Inst::Bin { op, a, b: Operand::Imm(j), .. }) => Some((*op, a.clone(), IrTy::I16.zext(*j))),
                _ => None,
            };
            let (n, by) = (*n, |op, k: i64| (op, IrTy::I16.zext(k)));
            let new = match (op, made(a)) {
                (BinOp::ShrU, Some((BinOp::Shl, x, up @ 1..=15))) if up != n => {
                    let shift = if n > up { by(BinOp::ShrU, n - up) } else { by(BinOp::Shl, up - n) };
                    Some((x, shift, by(BinOp::And, 0xffff >> n)))
                }
                (BinOp::Shl, Some((BinOp::Add, y, add))) => match made(&y) {
                    Some((BinOp::ShrU | BinOp::ShrS, x, down)) if down == n => Some((x, by(BinOp::And, 0xffff << n), by(BinOp::Add, add << n))),
                    Some((BinOp::And, y, m)) => match made(&y) {
                        Some((BinOp::ShrU | BinOp::ShrS, x, down)) if down == n => Some((x, by(BinOp::And, m << n), by(BinOp::Add, add << n))),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            };
            found.extend(new.map(|new| (b, k, *dst, new)));
        }
    }
    let did = !found.is_empty();
    for (b, k, dst, (x, (op, by), (op2, by2))) in found.into_iter().rev() {
        let t = f.new_vreg(IrTy::I16);
        f.blocks[b].insts[k] = Inst::Bin { op: op2, dst, a: Operand::Reg(t), b: Operand::Imm(by2) };
        f.blocks[b].insts.insert(k, Inst::Bin { op, dst: t, a: x, b: Operand::Imm(by) });
    }
    did
}

/// `(x >> 4) << 7`, a row of a map from a position, is one mask and one
/// shift by the difference; so is `rows[x >> 4]` with rows of 128 bytes, and
/// so are both where the row is cut to the size of the map. The
/// bits of the sign that `>>` brings in go out again, or stay where the
/// shorter shift puts them.
pub fn shift_once(f: &mut Func, in_addresses: bool) {
    let (from, uses) = (Origin::of(f), uses(f));
    // Cycles, about, of a shift, which may go through `xba`.
    let cost = |n: i64| if n < 6 { 2 * n } else { 3 + 2 * (8 - n).abs() };
    // What is shifted down and up again at (b, k), with that word and the bits
    // that are kept in between.
    let shifts = |b: usize, k: usize, r: VReg, up: i64| {
        let find = |r: VReg| from.find(f, &Operand::Reg(r), (b, k));
        if let Some(Inst::Bin { op: BinOp::And, dst, a: Operand::Reg(y), b: Operand::Imm(m) }) = find(r) {
            let Some(Inst::Bin { op: op @ (BinOp::ShrU | BinOp::ShrS), a: x, b: Operand::Imm(down @ 1..=15), .. }) = find(*y) else { return None };
            let shorter = cost((up - down).abs()) < cost(up) + if uses[y.0 as usize] == 1 { cost(*down) } else { 0 };
            let good = f.ty(*dst) == IrTy::I16 && (1..16).contains(&up) && uses[r.0 as usize] == 1 && shorter;
            return good.then(|| (*op, x.clone(), up, *down, IrTy::I16.zext(*m)));
        }
        let Some(Inst::Bin { op: op @ (BinOp::ShrU | BinOp::ShrS), dst, a: x, b: Operand::Imm(down) }) = from.find(f, &Operand::Reg(r), (b, k)) else {
            return None;
        };
        let steps = (up - down).abs() + 1;
        // (Down by 3 with a sign takes much more than by 2.)
        let good = f.ty(*dst) == IrTy::I16 && (1..16).contains(&up) && (1..16).contains(down) && (up > 1 || *down == 1 || (*op, *down) == (BinOp::ShrS, 3));
        (good && (uses[r.0 as usize] == 1 || steps < up)).then(|| (*op, x.clone(), up, *down, 0xffff))
    };
    let mut found = vec![];
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, i) in block.insts.iter().enumerate() {
            let s = match i {
                Inst::Bin { op: BinOp::Shl, dst, a: Operand::Reg(r), b: Operand::Imm(up) } if !in_addresses && f.ty(*dst) == IrTy::I16 => shifts(b, k, *r, *up),
                Inst::Bin { op: BinOp::Mul, dst, a: Operand::Reg(r), b: Operand::Imm(by) }
                    if !in_addresses && f.ty(*dst) == IrTy::I16 && by.count_ones() == 1 =>
                {
                    shifts(b, k, *r, by.trailing_zeros() as i64)
                }
                Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } if in_addresses => match addr.index {
                    Some((r, scale)) if scale.is_power_of_two() => shifts(b, k, r, scale.trailing_zeros() as i64),
                    _ => None,
                },
                _ => None,
            };
            found.extend(s.map(|s| (b, k, s)));
        }
    }
    for (b, k, (op, x, up, down, m)) in found.into_iter().rev() {
        let bin = |op, dst, a, b| Inst::Bin { op, dst, a, b: Operand::Imm(b) };
        let mask = |n: i64| m << n & 0xffff;
        let t = f.new_vreg(IrTy::I16);
        // (What is done before the last step, then what it does it to.)
        let (mut first, last) = match up >= down {
            true => (vec![bin(BinOp::And, t, x, mask(down))], t),
            false => {
                let u = f.new_vreg(IrTy::I16);
                (vec![bin(op, t, x, down - up), bin(BinOp::And, u, Operand::Reg(t), mask(up))], u)
            }
        };
        let rest = (up - down).max(0);
        let i = &mut f.blocks[b].insts[k];
        match i {
            Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } => addr.index = Some((last, 1 << rest)),
            Inst::Bin { op, a, b, .. } => (*op, *a, *b) = (BinOp::Shl, Operand::Reg(last), Operand::Imm(rest)),
            _ => unreachable!(),
        }
        f.blocks[b].insts.splice(k..k, first.drain(..));
    }
}

/// A signed byte that is only compared with constants, and only for being equal, needs
/// no sign: the constants take the byte's form.
pub fn compare_as_bytes(f: &mut Func) {
    let (defs, uses) = (def_counts(f), uses(f));
    let mut seen = vec![0u32; f.vregs.len()];
    let fits = |k: i64| (-128..128).contains(&IrTy::I16.sext(k));
    let mut count = |cc: &Cond, ty: &IrTy, a: &Operand, b: &Operand| {
        if let (Cond::Eq | Cond::Ne, IrTy::I16, Operand::Reg(r), Operand::Imm(k)) = (cc, ty, a, b) {
            seen[r.0 as usize] += fits(*k) as u32;
        }
    };
    for b in &f.blocks {
        for i in &b.insts {
            if let Inst::Cmp { cc, ty, a, b, .. } = i {
                count(cc, ty, a, b);
            }
        }
        if let Term::BrCmp { cc, ty, a, b, .. } = &b.term {
            count(cc, ty, a, b);
        }
    }
    let mut bytes = vec![false; f.vregs.len()];
    for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if let Inst::Conv { kind: kind @ ConvKind::Sext, dst, from: IrTy::I8, .. } = i {
            let r = dst.0 as usize;
            if defs[r] == 1 && uses[r] > 0 && seen[r] == uses[r] {
                *kind = ConvKind::Zext;
                bytes[r] = true;
            }
        }
    }
    let fix = |a: &Operand, b: &mut Operand| {
        if let (Operand::Reg(r), Operand::Imm(k)) = (a, b) {
            if bytes[r.0 as usize] {
                *k &= 0xff;
            }
        }
    };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            if let Inst::Cmp { a, b, .. } = i {
                fix(a, b);
            }
        }
        if let Term::BrCmp { a, b, .. } = &mut b.term {
            fix(a, b);
        }
    }
}

/// `rows[y]` with rows of 32 to 256 bytes and a `y` below 256: a shift of
/// its own, for the swap below.
fn bytes_times_rows(f: &mut Func) {
    let ones = Ones::of(f);
    for b in 0..f.blocks.len() {
        for k in (0..f.blocks[b].insts.len()).rev() {
            let (Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. }) = &f.blocks[b].insts[k] else { continue };
            let Some((r, scale @ (32 | 64 | 128 | 256))) = addr.index else { continue };
            if f.ty(r) != IrTy::I16 || ones.operand(&Operand::Reg(r), IrTy::I16) > 0xff {
                continue;
            }
            let t = f.new_vreg(IrTy::I16);
            if let Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } = &mut f.blocks[b].insts[k] {
                addr.index = Some((t, 1));
            }
            f.blocks[b].insts.insert(k, Inst::Bin { op: BinOp::Shl, dst: t, a: Operand::Reg(r), b: Operand::Imm(scale.trailing_zeros() as i64) });
        }
    }
}

/// Shifts by about a byte go through `xba`, where the bits that it brings
/// along are known to be 0 or nothing looks at them.
pub fn shift_by_swapping(f: &mut Func) {
    bytes_times_rows(f);
    let (mut want, mut ones) = (demanded(f), Ones::of(f));
    for b in 0..f.blocks.len() {
        let mut k = 0;
        while k < f.blocks[b].insts.len() {
            k += 1;
            let Inst::Bin { op: op @ (BinOp::Shl | BinOp::ShrU), dst, a: a @ Operand::Reg(_), b: Operand::Imm(n @ 5..=8) } = &f.blocks[b].insts[k - 1] else {
                continue;
            };
            let (op, dst, a, n) = (*op, *dst, a.clone(), *n as u32);
            if f.ty(dst) != IrTy::I16 {
                continue;
            }
            let (d, p, rest) = (want[dst.0 as usize], ones.operand(&a, IrTy::I16), 8 - n);
            // The bits that differ from those of the shift: lost, and brought
            // along.
            let (lost, extra) = match op {
                BinOp::Shl => ((p & 0xff00) << n & 0xffff, p >> 8 >> rest),
                _ => (p >> n & 0xff00, p << rest << 8 & 0xff00),
            };
            let mask = op == BinOp::ShrU && extra & d != 0;
            if lost & d != 0 || extra & d != 0 && !mask || op == BinOp::ShrU && n == 5 {
                continue;
            }
            let mut new = vec![];
            let mut last = a;
            let mut then = |f: &mut Func, op: Option<BinOp>, n: i64| {
                let (r, a) = (f.new_vreg(IrTy::I16), last.clone());
                last = Operand::Reg(r);
                new.push(match op {
                    Some(op) => Inst::Bin { op, dst: r, a, b: Operand::Imm(n) },
                    None => Inst::Conv { kind: ConvKind::Swap, dst: r, src: a, from: IrTy::I16 },
                });
            };
            if op == BinOp::ShrU && rest > 0 {
                then(f, Some(BinOp::Shl), rest as i64);
            }
            then(f, None, 0);
            if op == BinOp::Shl && rest > 0 {
                then(f, Some(BinOp::ShrU), rest as i64);
            }
            if mask {
                then(f, Some(BinOp::And), 0xff);
            }
            crate::copy::set_def(new.last_mut().unwrap(), dst);
            let n = new.len();
            f.blocks[b].insts.splice(k - 1..k, new);
            k += n - 1;
            // What was known of the bits nobody looks at may no longer hold.
            (want, ones) = (demanded(f), Ones::of(f));
        }
    }
}

/// `7 - x` with an `x` from 0 to 7 is `x ^ 7`.
pub fn flip(f: &mut Func) {
    let ones = Ones::of(f);
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let Inst::Bin { op: BinOp::Sub, dst, a: Operand::Imm(c), b: x @ Operand::Reg(_) } = &f.blocks[b].insts[k] else { continue };
            let t = f.ty(*dst);
            let c = t.zext(*c) as u64;
            if t.size() <= 2 && c & (c + 1) == 0 && ones.operand_at(x, t, (b, k)) & !c == 0 {
                f.blocks[b].insts[k] = Inst::Bin { op: BinOp::Xor, dst: *dst, a: x.clone(), b: Operand::Imm(c as i64) };
            }
        }
    }
}

/// Widens bytes without clearing the upper half where nothing looks at it.
pub fn widen_loosely(f: &mut Func) {
    let want = demanded(f);
    for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
        if let Inst::Conv { kind: k @ (ConvKind::Zext | ConvKind::Sext), dst, from: IrTy::I8, .. } = i {
            if f.vregs[dst.0 as usize] == IrTy::I16 && want[dst.0 as usize] & 0xff00 == 0 {
                *k = ConvKind::Any;
            }
        }
    }
}

pub fn simplify(f: &mut Func) -> bool {
    let ones = Ones::of(f);
    let from = Origin::of(f);
    let mut did = false;
    // What an instruction computes stays the same, so the analyses hold.
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            for _ in 0..4 {
                let Some(new) = rewrite(f, &ones, &from, (b, k)) else { break };
                f.blocks[b].insts[k] = new;
                did = true;
            }
        }
        while let Term::BrCmp { cc, a, b: with, t, f: no, .. } = &f.blocks[b].term {
            let Some((cc, ty, a)) = compare_source(f, &ones, &from, *cc, a, with, (b, f.blocks[b].insts.len())) else { break };
            f.blocks[b].term = Term::BrCmp { cc, ty, a, b: Operand::Imm(0), t: *t, f: *no };
            did = true;
        }
        if let Term::BrCmp { cc, ty, a, b: with, t, f: no } = &f.blocks[b].term {
            let new = match compare(&ones, *cc, *ty, a, with) {
                Some(Compared::Known(v)) => Some(Term::Jmp(if v { *t } else { *no })),
                Some(Compared::As(cc, a, b)) => Some(Term::BrCmp { cc, ty: *ty, a, b, t: *t, f: *no }),
                None => None,
            };
            if let Some(new) = new {
                f.blocks[b].term = new;
                did = true;
            }
        }
    }
    did |= merge_range_checks(f, &ones);
    did | by_demand(f)
}

/// The signed 16-bit values for which `x cc k` holds, when they are a range.
fn range(cc: Cond, k: i64) -> Option<(i64, i64)> {
    let k = IrTy::I16.sext(k);
    match cc {
        Cond::LtS => Some((-0x8000, k - 1)),
        Cond::LeS => Some((-0x8000, k)),
        Cond::GtS => Some((k + 1, 0x7fff)),
        Cond::GeS => Some((k, 0x7fff)),
        _ => None,
    }
}

/// `x >= lo && x < hi`, signed, is one unsigned comparison of `x - lo`, and
/// `x >= 0 && x < n` for an `n` that is not negative one of `x`.
fn merge_range_checks(f: &mut Func, ones: &Ones) -> bool {
    let preds = f.preds();
    let mut did = false;
    for a in 0..f.blocks.len() {
        let Term::BrCmp { cc: c1, ty: IrTy::I16, a: x, b: Operand::Imm(k1), t: t1, f: f1 } = f.blocks[a].term.clone() else { continue };
        if x.reg().is_none() {
            continue;
        }
        for (b, out, c1) in [(t1, f1, c1), (f1, t1, c1.negate())] {
            let next = &f.blocks[b.0 as usize];
            if b == out || b.0 as usize == a || !next.insts.is_empty() || preds[b.0 as usize].len() != 1 {
                continue;
            }
            let Term::BrCmp { cc: c2, ty: IrTy::I16, a: y, b: k2, t: t2, f: f2 } = &next.term else { continue };
            let (c2, y, k2) = if *y == x { (*c2, y, k2) } else { (c2.swap(), k2, y) };
            if *y != x {
                continue;
            }
            // To `inside` if both hold, else to `out`.
            let (c2, inside) = if *f2 == out {
                (c2, *t2)
            } else if *t2 == out {
                (c2.negate(), *f2)
            } else {
                continue;
            };
            let Some((lo1, hi1)) = range(c1, k1) else { continue };
            let (lo, count) = match k2 {
                Operand::Imm(k2) => {
                    let Some((lo2, hi2)) = range(c2, *k2) else { continue };
                    let (lo, hi) = (lo1.max(lo2), hi1.min(hi2));
                    if lo > hi || lo == -0x8000 || hi == 0x7fff {
                        continue;
                    }
                    (lo, Operand::Imm(hi - lo + 1))
                }
                n if (lo1, hi1) == (0, 0x7fff) && c2 == Cond::LtS && ones.positive(n, IrTy::I16) => (0, n.clone()),
                _ => continue,
            };
            let mut from = x.clone();
            if lo != 0 {
                let r = f.new_vreg(IrTy::I16);
                f.blocks[a].insts.push(Inst::Bin { op: BinOp::Add, dst: r, a: x.clone(), b: Operand::Imm(IrTy::I16.zext(-lo)) });
                from = Operand::Reg(r);
            }
            f.blocks[a].term = Term::BrCmp { cc: Cond::LtU, ty: IrTy::I16, a: from, b: count, t: inside, f: out };
            did = true;
            break;
        }
    }
    did
}

/// `if (enemy.life > 0)` with a signed byte that is widened for nothing else:
/// the byte is compared as it is.
pub fn compare_the_byte(f: &mut Func) {
    let (defs, uses) = (def_counts(f), uses(f));
    let mut bytes = std::collections::HashMap::new();
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        if let Inst::Conv { kind: ConvKind::Sext, dst, src: src @ Operand::Reg(r), from: IrTy::I8 } = i {
            if f.ty(*dst) == IrTy::I16 && defs[dst.0 as usize] == 1 && uses[dst.0 as usize] == 1 && defs[r.0 as usize] == 1 {
                bytes.insert(*dst, src.clone());
            }
        }
    }
    let narrow = |cc: &Cond, ty: &mut IrTy, a: &mut Operand, b: &mut Operand| {
        let (Operand::Reg(r), Operand::Imm(k), IrTy::I16) = (&*a, &mut *b, &*ty) else { return };
        let Some(byte) = bytes.get(r) else { return };
        if cc.is_signed() && (-128..128).contains(&IrTy::I16.sext(*k)) {
            *k &= 0xff;
            (*a, *ty) = (byte.clone(), IrTy::I8);
        }
    };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            if let Inst::Cmp { cc, ty, a, b, .. } = i {
                narrow(cc, ty, a, b);
            }
        }
        if let Term::BrCmp { cc, ty, a, b, .. } = &mut b.term {
            narrow(cc, ty, a, b);
        }
    }
}
