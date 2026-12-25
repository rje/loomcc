//! Per-function analyses the code generator needs: liveness, use counts,
//! which values can stay in the accumulator, and value homes.

use loomcc_ir::*;

/// A dense bit set over virtual registers.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Bits(Vec<u64>);

impl Bits {
    pub fn new(n: usize) -> Bits {
        Bits(vec![0; n.div_ceil(64)])
    }
    pub fn set(&mut self, i: u32) {
        self.0[(i / 64) as usize] |= 1 << (i % 64);
    }
    pub fn clear(&mut self, i: u32) {
        self.0[(i / 64) as usize] &= !(1 << (i % 64));
    }
    pub fn get(&self, i: u32) -> bool {
        self.0[(i / 64) as usize] >> (i % 64) & 1 != 0
    }
    pub fn union_with(&mut self, o: &Bits) -> bool {
        let mut changed = false;
        for (a, b) in self.0.iter_mut().zip(&o.0) {
            let n = *a | *b;
            if n != *a {
                *a = n;
                changed = true;
            }
        }
        changed
    }
    pub fn iter(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().enumerate().flat_map(|(w, &bits)| (0..64).filter(move |b| bits >> b & 1 != 0).map(move |b| (w * 64 + b) as u32))
    }
}

pub struct Liveness {
    pub live_in: Vec<Bits>,
    pub live_out: Vec<Bits>,
}

pub fn liveness(f: &Func) -> Liveness {
    let n = f.vregs.len();
    let nb = f.blocks.len();
    let mut gen = vec![Bits::new(n); nb];
    let mut kill = vec![Bits::new(n); nb];
    for (bi, b) in f.blocks.iter().enumerate() {
        for i in &b.insts {
            for u in i.uses() {
                if !kill[bi].get(u.0) {
                    gen[bi].set(u.0);
                }
            }
            if let Some(d) = i.def() {
                kill[bi].set(d.0);
            }
        }
        for u in b.term.uses() {
            if !kill[bi].get(u.0) {
                gen[bi].set(u.0);
            }
        }
    }
    let mut live_in = vec![Bits::new(n); nb];
    let mut live_out = vec![Bits::new(n); nb];
    let mut changed = true;
    while changed {
        changed = false;
        for bi in (0..nb).rev() {
            let mut out = Bits::new(n);
            for s in f.blocks[bi].term.succs() {
                out.union_with(&live_in[s.0 as usize]);
            }
            let mut inn = out.clone();
            for w in 0..inn.0.len() {
                inn.0[w] = gen[bi].0[w] | (out.0[w] & !kill[bi].0[w]);
            }
            if inn != live_in[bi] {
                live_in[bi] = inn;
                changed = true;
            }
            live_out[bi] = out;
        }
    }
    Liveness { live_in, live_out }
}

/// Registers live after each instruction of a block (index i: after
/// insts[i]; the last entry is before the terminator... i.e. live across
/// the terminator's uses are included).
pub fn live_after(f: &Func, lv: &Liveness, bi: usize) -> Vec<Bits> {
    let b = &f.blocks[bi];
    let mut live = lv.live_out[bi].clone();
    for u in b.term.uses() {
        live.set(u.0);
    }
    let mut out = vec![Bits::new(f.vregs.len()); b.insts.len()];
    for (k, i) in b.insts.iter().enumerate().rev() {
        out[k] = live.clone();
        if let Some(d) = i.def() {
            live.clear(d.0);
        }
        for u in i.uses() {
            live.set(u.0);
        }
    }
    out
}

pub fn use_counts(f: &Func) -> Vec<u32> {
    let mut c = vec![0u32; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            for u in i.uses() {
                c[u.0 as usize] += 1;
            }
        }
        for u in b.term.uses() {
            c[u.0 as usize] += 1;
        }
    }
    c
}

pub fn def_counts(f: &Func) -> Vec<u32> {
    let mut c = vec![0u32; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            if let Some(d) = i.def() {
                c[d.0 as usize] += 1;
            }
        }
    }
    for r in f.param_regs.iter().flatten() {
        c[r.0 as usize] += 1;
    }
    if let Some(r) = f.sret_reg {
        c[r.0 as usize] += 1;
    }
    c
}

/// Registers used as the base of a pointer access (they want a direct-page
/// home for `[dp],y`).
pub fn pointer_bases(f: &Func) -> Vec<bool> {
    let mut v = vec![false; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            let addrs: Vec<&Addr> = match i {
                Inst::Load { addr, .. } | Inst::Store { addr, .. } => vec![addr],
                Inst::Memcpy { dst, src, .. } => vec![dst, src],
                Inst::Memset { dst, .. } => vec![dst],
                Inst::Call { sret: Some(a), .. } => vec![a],
                _ => vec![],
            };
            for a in addrs {
                // (A near pointer needs direct page only to be indexed.)
                if let Base::Reg(r) = a.base.clone() {
                    if f.ty(r) == IrTy::I16 && a.index.is_none() {
                        continue;
                    }
                    v[r.0 as usize] = true;
                }
            }
        }
    }
    v
}

/// A function's blocks in the order they run in, and its loops.
struct Nest {
    /// Blocks before those they go to, but for loops.
    order: Vec<usize>,
    /// The place of each block there.
    pos: Vec<usize>,
    succs: Vec<Vec<usize>>,
    /// The place of each loop's head, and whether each place is in the loop:
    /// inner loops first.
    loops: Vec<(usize, Vec<bool>)>,
}

/// The blocks of each loop, inner loops first.
pub fn loops(f: &Func) -> Vec<Vec<usize>> {
    let n = Nest::of(f);
    n.loops.iter().map(|(_, body)| (0..body.len()).filter(|&k| body[k]).map(|k| n.order[k]).collect()).collect()
}

impl Nest {
    fn of(f: &Func) -> Nest {
        let nb = f.blocks.len();
        let succs: Vec<Vec<usize>> = f.blocks.iter().map(|b| b.term.succs().iter().map(|s| s.0 as usize).collect()).collect();
        // Blocks before those they go to, but for loops.
        let mut order = Vec::new();
        let mut seen = vec![false; nb];
        let mut work = vec![(0usize, 0usize)];
        seen[0] = true;
        while let Some((b, k)) = work.last_mut() {
            if let Some(&s) = succs[*b].get(*k) {
                *k += 1;
                if !std::mem::replace(&mut seen[s], true) {
                    work.push((s, 0));
                }
            } else {
                order.push(*b);
                work.pop();
            }
        }
        order.reverse();
        let mut pos = vec![usize::MAX; nb];
        order.iter().enumerate().for_each(|(k, &b)| pos[b] = k);
        let mut preds: Vec<Vec<usize>> = vec![vec![]; nb];
        order.iter().for_each(|&b| succs[b].iter().for_each(|&s| preds[s].push(b)));
        // Dominators, by place in the order.
        let mut dom = vec![usize::MAX; order.len()];
        dom[0] = 0;
        let mut changed = true;
        while changed {
            changed = false;
            for k in 1..order.len() {
                let mut d = usize::MAX;
                for p in preds[order[k]].iter().map(|&p| pos[p]).filter(|&p| dom[p] != usize::MAX) {
                    let mut p = p;
                    while d != usize::MAX && p != d {
                        if p > d {
                            p = dom[p];
                        } else {
                            d = dom[d];
                        }
                    }
                    d = p;
                }
                changed |= dom[k] != d;
                dom[k] = d;
            }
        }
        let dominates = |a: usize, mut b: usize| {
            while b > a {
                b = dom[b];
            }
            a == b
        };
        // The loops, by the place of their heads: the blocks from which a way back
        // is reached.
        let mut loops: Vec<(usize, Vec<bool>)> = Vec::new();
        for h in (0..order.len()).rev() {
            let mut body = vec![false; order.len()];
            let mut work: Vec<usize> = preds[order[h]].iter().map(|&p| pos[p]).filter(|&p| dominates(h, p)).collect();
            if work.is_empty() {
                continue;
            }
            body[h] = true;
            while let Some(b) = work.pop() {
                if !std::mem::replace(&mut body[b], true) {
                    work.extend(preds[order[b]].iter().map(|&p| pos[p]));
                }
            }
            loops.push((h, body));
        }
        loops.sort_by_key(|(_, body)| body.iter().filter(|b| **b).count());
        Nest { order, pos, succs, loops }
    }
}

/// About how often each block runs, in sixteenths of a call: a branch goes
/// either way alike, but stays in its loop seven times out of eight.
pub fn frequency(f: &Func) -> Vec<u32> {
    let nb = f.blocks.len();
    let Nest { order, pos, succs, loops } = Nest::of(f);
    let share: Vec<Vec<f64>> = (0..order.len())
        .map(|k| {
            let to = &succs[order[k]];
            let inner = loops.iter().find(|(_, body)| body[k]);
            let part: Vec<f64> = to.iter().map(|&s| if inner.is_some_and(|(_, body)| !body[pos[s]]) { 1.0 } else { 7.0 }).collect();
            let sum: f64 = part.iter().sum();
            part.iter().map(|p| p / sum).collect()
        })
        .collect();
    // For one round of a loop (or one call), given how often the loops in it
    // go round; the second result is what comes back to its head.
    let mut again = vec![0f64; order.len()];
    let round = |h: usize, body: &dyn Fn(usize) -> bool, again: &[f64]| {
        let mut often = vec![0f64; order.len()];
        often[h] = 1.0;
        let mut back = 0.0;
        for k in (h..order.len()).filter(|&k| body(k)) {
            if k != h {
                often[k] /= 1.0 - again[k];
            }
            for (&s, p) in succs[order[k]].iter().zip(&share[k]) {
                let s = pos[s];
                if s == h {
                    back += often[k] * p;
                } else if s > k {
                    often[s] += often[k] * p;
                }
            }
        }
        (often, back)
    };
    for (h, body) in &loops {
        again[*h] = round(*h, &|k| body[k], &again).1.min(0.97);
    }
    let first = 1.0 / (1.0 - again[0]);
    let (often, _) = round(0, &|_| true, &again);
    let mut all = vec![1u32; nb];
    for (k, &b) in order.iter().enumerate() {
        all[b] = ((often[k] * first * 16.0) as u32).clamp(1, 1 << 24);
    }
    all
}

/// For each long, which of its words is 0 whatever happens.
pub fn zero_words(f: &Func) -> Vec<[bool; 2]> {
    let full = |r: VReg| f.ty(r).mask() as u32;
    let mut ones = vec![0u32; f.vregs.len()];
    f.param_regs.iter().flatten().chain(&f.sret_reg).for_each(|r| ones[r.0 as usize] = full(*r));
    loop {
        let mut changed = false;
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            let Some(d) = i.def() else { continue };
            let of = |o: &Operand| match o {
                Operand::Imm(k) => *k as u32 & full(d),
                Operand::Reg(r) => ones[r.0 as usize],
                _ => !0,
            };
            let n = match i {
                Inst::Mov { src, .. } => of(src),
                Inst::Conv { kind: ConvKind::Zext | ConvKind::Trunc, src, from, .. } => of(src) & from.mask() as u32,
                Inst::Conv { kind: ConvKind::Part(k), src, .. } if *k < 32 => of(src) >> k,
                Inst::Cmp { .. } => 1,
                Inst::Bin { op, a, b, .. } => match (op, b) {
                    (BinOp::And, _) => of(a) & of(b),
                    (BinOp::Or | BinOp::Xor, _) => of(a) | of(b),
                    (BinOp::Shl, Operand::Imm(k @ 0..=31)) => of(a) << k,
                    (BinOp::ShrU, Operand::Imm(k @ 0..=31)) => of(a) >> k,
                    _ => !0,
                },
                _ => !0,
            };
            let n = ones[d.0 as usize] | n & full(d);
            changed |= n != ones[d.0 as usize];
            ones[d.0 as usize] = n;
        }
        if !changed {
            break;
        }
    }
    ones.iter().zip(&f.vregs).map(|(n, t)| [0, 16].map(|k| *t == IrTy::I32 && n >> k & 0xffff == 0)).collect()
}

/// How far from zero the value of each 16-bit register can be, read as a
/// signed number: no further than 2 to this power; 16 if nothing is known.
pub fn magnitude(f: &Func) -> Vec<u32> {
    let mut most = vec![0u32; f.vregs.len()];
    let params = f.param_regs.iter().flatten().chain(&f.sret_reg);
    params.for_each(|r| most[r.0 as usize] = 16);
    loop {
        let mut changed = false;
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            let Some(d) = i.def() else { continue };
            let n = if f.ty(d) == IrTy::I16 { magnitude_of(i, &most).min(16) } else { 16 };
            // (What cannot be held may have wrapped: anything.)
            let n = if n > 14 { 16 } else { n };
            if n > most[d.0 as usize] {
                most[d.0 as usize] = n;
                changed = true;
            }
        }
        if !changed {
            return most;
        }
    }
}

pub fn magnitude_of_operand(o: &Operand, most: &[u32]) -> u32 {
    match o {
        Operand::Imm(k) => (*k as i16 as i64).unsigned_abs().next_power_of_two().trailing_zeros(),
        Operand::Reg(r) => most[r.0 as usize],
        _ => 16,
    }
}

/// The value of each 16-bit register is below 2 to this power; 16 if nothing
/// is known.
pub fn width(f: &Func) -> Vec<u32> {
    let mut bits = vec![0u32; f.vregs.len()];
    f.param_regs.iter().flatten().chain(&f.sret_reg).for_each(|r| bits[r.0 as usize] = 16);
    loop {
        let mut changed = false;
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            let Some(d) = i.def() else { continue };
            let n = if f.ty(d) == IrTy::I16 { width_of(i, &bits).min(16) } else { 16 };
            if n > bits[d.0 as usize] {
                bits[d.0 as usize] = n;
                changed = true;
            }
        }
        if !changed {
            return bits;
        }
    }
}

pub fn width_of_operand(o: &Operand, bits: &[u32]) -> u32 {
    match o {
        Operand::Imm(k) => 16 - (*k as u16).leading_zeros(),
        Operand::Reg(r) => bits[r.0 as usize],
        _ => 16,
    }
}

fn width_of(i: &Inst, bits: &[u32]) -> u32 {
    let of = |o: &Operand| width_of_operand(o, bits);
    match i {
        Inst::Mov { src, .. } => of(src),
        Inst::Conv { kind: ConvKind::Zext, from: IrTy::I8, .. } => 8,
        Inst::Cmp { .. } => 1,
        Inst::Bin { op, a, b, .. } => match (op, b) {
            (BinOp::And, _) => of(a).min(of(b)),
            (BinOp::Or | BinOp::Xor, _) => of(a).max(of(b)),
            (BinOp::Add, _) => of(a).max(of(b)) + 1,
            (BinOp::Mul, _) => of(a) + of(b),
            (BinOp::Shl, Operand::Imm(k @ 0..=15)) => of(a) + *k as u32,
            (BinOp::ShrU, Operand::Imm(k @ 0..=15)) => of(a).saturating_sub(*k as u32),
            // (Not by zero: that gives what the hardware gives.)
            (BinOp::DivU, Operand::Imm(k)) if k & 0xffff != 0 => of(a),
            (BinOp::RemU, Operand::Imm(k)) if k & 0xffff != 0 => of(a).min(of(b)),
            _ => 16,
        },
        _ => 16,
    }
}

fn magnitude_of(i: &Inst, most: &[u32]) -> u32 {
    let of = |o: &Operand| magnitude_of_operand(o, most);
    match i {
        Inst::Mov { src, .. } => of(src),
        Inst::Conv { kind: ConvKind::Zext, from: IrTy::I8, .. } => 8,
        Inst::Conv { kind: ConvKind::Sext, from: IrTy::I8, .. } => 7,
        Inst::Cmp { .. } => 0,
        Inst::Bin { op, a, b, .. } => match (op, b) {
            (BinOp::Add | BinOp::Sub, _) => of(a).max(of(b)) + 1,
            (BinOp::Mul, _) => of(a) + of(b),
            (BinOp::And, Operand::Imm(k)) if (0..0x4000).contains(&(k & 0xffff)) => of(b),
            // (Of numbers of n bits and a sign comes such a one.)
            (BinOp::And | BinOp::Or | BinOp::Xor, _) => of(a).max(of(b)) + 1,
            (BinOp::Shl, Operand::Imm(k @ 0..=15)) => of(a) + *k as u32,
            (BinOp::ShrS, Operand::Imm(k @ 0..=15)) => of(a).saturating_sub(*k as u32),
            (BinOp::ShrU, Operand::Imm(k @ 1..=15)) => 16 - *k as u32,
            _ => 16,
        },
        _ => 16,
    }
}
