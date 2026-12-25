//! Value homes: which values stay in the accumulator between two
//! instructions, which get a direct-page word (the 816-tcc scratch
//! registers $00-$17 and $20-$27), and which live in the function's static
//! frame (the compiled stack, bank $7E).

use crate::analysis::*;
use crate::isel::{in_reach, in_reach_of_variable};
use loomcc_ir::*;

/// Direct-page words the allocator may hand out. $18-$1F (tcc__r9/r10)
/// are the code generator's own scratch.
pub const DP_POOL: &[u8] = &[0x00, 0x02, 0x04, 0x06, 0x08, 0x0a, 0x0c, 0x0e, 0x10, 0x12, 0x14, 0x16, 0x20, 0x22, 0x24, 0x26];
/// Scratch: one pointer ($1c-$1f, tcc__r10) and one word pair ($18-$1b).
pub const SCRATCH_PTR: u8 = 0x1c;
pub const SCRATCH_PTR2: u8 = 0x18;
pub const SCRATCH_WORD: u8 = 0x18;
/// Where A is parked while an address is prepared.
pub const SAVE_A: u8 = 0x1a;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    /// Not stored anywhere (dead, or consumed straight from A).
    None,
    Dp(u8),
    /// Byte offset in the function's static frame.
    Frame(u32),
    /// The X index register (8/16-bit values only).
    X,
    /// The Y index register.
    Y,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdxReg {
    X,
    Y,
}

/// How variables are reached.
#[derive(Clone, Copy)]
pub struct Frames<'a> {
    /// Frame slots may be out of reach (see `inst_uses_reg`).
    pub slot_x: bool,
    /// Is this variable in the data bank?
    pub near: &'a dyn Fn(&str) -> bool,
    /// Do the arguments of this call go to the stack, with nothing else to
    /// do before that?
    pub pushes: &'a dyn Fn(&Callee) -> bool,
}

/// The loads just before a call whose results are its arguments and nothing
/// else: they are pushed from where they are.
fn pushed_from_memory(f: &Func, insts: &[Inst], k: usize, frames: Frames, uses: &[u32], defs: &[u32]) -> std::ops::Range<usize> {
    let Inst::Call { callee, args, arg_kinds, .. } = &insts[k] else { return k..k };
    if !(frames.pushes)(callee) || arg_kinds.iter().any(|a| matches!(a, ParamKind::Aggregate(_))) {
        return k..k;
    }
    let only = |i: &Inst| match i {
        Inst::Load { dst, addr, volatile: false } => {
            let once = uses[dst.0 as usize] == 1 && defs[dst.0 as usize] == 1 && args.contains(&Operand::Reg(*dst));
            // (A pointer in a register that is not in direct page would go
            // through scratch for each word.)
            once && (f.ty(*dst) != IrTy::Ptr && f.ty(*dst) != IrTy::I32 || simple(f, addr))
        }
        _ => false,
    };
    let first = insts[..k].iter().rposition(|i| !only(i)).map_or(0, |j| j + 1);
    first..k
}

impl Frames<'_> {
    /// `variable,y`: there is no such mode for 24 bits.
    fn reaches_by_y(&self, b: &Base) -> bool {
        matches!(b, Base::Global(g) if (self.near)(g))
    }
}

/// Does the code generator use `r` while emitting `inst`, other than to
/// read or write `v` (the candidate living in `r`) as its own index?
/// Must agree with isel.rs; when in doubt, say yes.
///
/// `homes`: those given out so far. `slot_x`: frame slots may lie beyond
/// direct-page reach of a frame on the hardware stack, where any slot access
/// goes through X (dynframe).
fn inst_uses_reg(f: &Func, inst: &Inst, r: IdxReg, v: VReg, homes: &[Home], frames: Frames) -> bool {
    let slot_x = frames.slot_x;
    let in_y = |p: VReg| homes[p.0 as usize] == Home::Y;
    let addr_uses = |a: &Addr, width2: bool| -> bool {
        match &a.base {
            // A near pointer is itself the index.
            Base::Reg(p) if f.ty(*p) == IrTy::I16 && a.index.is_none() => {
                let neg = !in_reach(a.offset);
                match r {
                    IdxReg::X => *p != v && !in_y(*p) || neg,
                    IdxReg::Y => a.offset == 0 && width2 && *p != v,
                }
            }
            Base::Reg(_) => {
                let neg = !in_reach(a.offset);
                match r {
                    IdxReg::Y => match a.index {
                        None => !neg && (a.offset != 0 || width2),
                        Some((i, s)) => !(i == v && s == 1 && a.offset == 0 && !width2),
                    },
                    // Staging a pointer that is not in direct page keeps a
                    // forwarded index in X; a wide load through a pointer
                    // may use X to avoid overwriting its own pointer.
                    IdxReg::X => width2 || a.index.is_some_and(|(i, _)| i != v),
                }
            }
            Base::Slot(_) if slot_x => r == IdxReg::X,
            _ => match r {
                IdxReg::X => match a.index {
                    None => false,
                    Some((i, s)) => {
                        let plain = s == 1 && in_reach_of_variable(a.offset);
                        !(plain && (i == v || in_y(i) && frames.reaches_by_y(&a.base)))
                    }
                },
                IdxReg::Y => false,
            },
        }
    };
    let w2 = |t: IrTy| matches!(t, IrTy::I32 | IrTy::Ptr);
    match inst {
        Inst::Call { .. } | Inst::Memcpy { .. } | Inst::Memset { .. } => true,
        Inst::Load { dst, addr, .. } => addr_uses(addr, w2(f.ty(*dst))),
        Inst::Store { addr, ty, .. } => addr_uses(addr, w2(*ty)),
        Inst::Lea { .. } => false,
        Inst::MulWide { .. } => true,
        Inst::Bin { op, a, b, dst } => {
            let t = f.ty(*dst);
            match op {
                BinOp::Shl | BinOp::ShrS | BinOp::ShrU => b.imm().is_none() && r == IdxReg::Y,
                BinOp::Mul => a.imm().is_none() && b.imm().is_none() && r == IdxReg::X || t == IrTy::I32,
                BinOp::DivU | BinOp::RemU | BinOp::DivS | BinOp::RemS => {
                    let pow2 = b.imm().is_some_and(|k| {
                        let k = k & 0xffff;
                        k != 0 && k & (k - 1) == 0
                    });
                    !(pow2 && matches!(op, BinOp::DivU | BinOp::RemU | BinOp::DivS)) && r == IdxReg::X || t == IrTy::I32
                }
                _ => t == IrTy::I32 && false,
            }
        }
        _ => false,
    }
}

pub fn term_uses_reg(f: &Func, t: &Term, r: IdxReg) -> bool {
    match t {
        Term::Switch { .. } => r == IdxReg::X,
        Term::Ret(Some(_)) => r == IdxReg::X && f.ret.is_some_and(|t| matches!(t, IrTy::I32 | IrTy::Ptr)),
        _ => false,
    }
}

pub struct Alloc {
    pub homes: Vec<Home>,
    /// Kept in A from its definition to its single use in the next
    /// instruction.
    pub forwarded: Vec<bool>,
    /// Loads used once, by the next instruction, as its second operand: the
    /// address, read in place by that instruction (`sbc [dp],y`).
    pub folded: Vec<Option<Addr>>,
    /// 32-bit results that the next instruction stores: each word goes to its
    /// place there when it is made.
    pub into: Vec<Option<Addr>>,
    /// 8-bit values whose 16-bit home always has a zero high byte.
    pub clean8: Vec<bool>,
    pub uses: Vec<u32>,
    /// Frame layout.
    pub param_offsets: Vec<u32>,
    pub sret_offset: Option<u32>,
    pub slot_offsets: Vec<u32>,
    pub frame_size: u32,
    /// Direct-page words this function writes (for callers' allocation).
    pub dp_used: Vec<u8>,
    /// Parameters whose home is not their slot (copied at entry).
    pub param_copies: Vec<(u32, Home, IrTy)>,
}

fn words(t: IrTy) -> u32 {
    match t {
        IrTy::I8 | IrTy::I16 => 1,
        IrTy::I32 | IrTy::Ptr => 2,
    }
}

/// Does `inst` take the register `v` in a position the code generator can
/// feed from the accumulator?
fn accepts_a(f: &Func, inst: &Inst, v: VReg) -> bool {
    let is = |o: &Operand| o == &Operand::Reg(v);
    let narrow = |t: IrTy| matches!(t, IrTy::I8 | IrTy::I16);
    let count = inst.uses().iter().filter(|&&u| u == v).count();
    if count != 1 {
        return false;
    }
    let near = |a: &Addr| a.base == Base::Reg(v) && a.index.is_none() && narrow(f.ty(v));
    match inst {
        Inst::Mov { dst, src } => is(src) && narrow(f.ty(*dst)),
        Inst::Bin { dst, a, b, .. } => (is(a) || is(b)) && narrow(f.ty(*dst)),
        Inst::Un { dst, a, .. } => is(a) && narrow(f.ty(*dst)),
        Inst::MulWide { a, b, .. } => is(a) || is(b),
        // (A subtraction takes it from memory.)
        Inst::AddWord { minus, b, .. } => is(b) && !minus,
        Inst::Cmp { ty, .. } => narrow(*ty),
        Inst::Conv { src, .. } => is(src),
        Inst::Store { src, addr, .. } => is(src) || addr.index.is_some_and(|(r, _)| r == v) || near(addr),
        Inst::Load { addr, .. } if near(addr) => true,
        Inst::Load { addr, .. } | Inst::Lea { addr, .. } => addr.index.is_some_and(|(r, _)| r == v) && addr.base != Base::Reg(v),
        _ => false,
    }
}

fn term_accepts_a(t: &Term, v: VReg) -> bool {
    let is = |o: &Operand| o == &Operand::Reg(v);
    match t {
        Term::Ret(Some(o)) => is(o),
        Term::Br { cond, .. } => is(cond),
        Term::BrCmp { ty, a, b, .. } => matches!(ty, IrTy::I8 | IrTy::I16) && (is(a) ^ is(b)),
        Term::Switch { val, .. } => is(val),
        _ => false,
    }
}

/// Does the defining instruction leave its result in A?
fn defines_in_a(f: &Func, inst: &Inst) -> bool {
    match inst {
        Inst::Mov { dst, .. } | Inst::Bin { dst, .. } | Inst::Un { dst, .. } | Inst::Conv { dst, .. } | Inst::Load { dst, .. } | Inst::Lea { dst, .. } => {
            matches!(f.ty(*dst), IrTy::I8 | IrTy::I16)
        }
        Inst::Cmp { .. } => true,
        Inst::Call { dst: Some(d), .. } => matches!(f.ty(*d), IrTy::I8 | IrTy::I16),
        _ => false,
    }
}

/// `clobber` gives the direct-page words a call may overwrite (its callee
/// tree's words; everything for code outside the module).
pub fn allocate(f: &Func, dp_allowed: &[u8], clobber: &dyn Fn(&Callee) -> Vec<u8>) -> Alloc {
    allocate_ext(f, dp_allowed, clobber, &|_, _| None, Frames { slot_x: false, near: &|_| false, pushes: &|_| false })
}

/// The home a callee has for an argument, if it is known.
pub type Wants<'a> = &'a dyn Fn(&Callee, usize) -> Option<Home>;

/// Destination and source of a `mov` between registers, or of a byte widened
/// to 16 bits, whose high byte nobody misses: with the same home it is free.
fn copied(f: &Func, i: &Inst) -> Option<(VReg, VReg)> {
    match i {
        Inst::Mov { dst, src: Operand::Reg(s) } if f.ty(*dst) == f.ty(*s) => Some((*dst, *s)),
        Inst::Conv { kind: ConvKind::Zext | ConvKind::Any, dst, src: Operand::Reg(s), from: IrTy::I8 } if f.ty(*s) == IrTy::I8 && words(f.ty(*dst)) == 1 => {
            Some((*dst, *s))
        }
        _ => None,
    }
}

/// A word, the long that it is cut from or that is made of it, and which of
/// the long's words it is: in the same place it is free.
fn halved(f: &Func, i: &Inst) -> Option<(VReg, VReg, u32)> {
    let Inst::Conv { kind, dst, src: Operand::Reg(s), from } = i else { return None };
    match (kind, from, f.ty(*dst)) {
        (ConvKind::Trunc, IrTy::I32, IrTy::I16) => Some((*dst, *s, 0)),
        (ConvKind::Part(16), IrTy::I32, IrTy::I16) => Some((*dst, *s, 1)),
        (ConvKind::Zext, IrTy::I16, IrTy::I32) => Some((*s, *dst, 0)),
        _ => None,
    }
    .filter(|(w, l, _)| f.ty(*w) == IrTy::I16 && f.ty(*l) == IrTy::I32)
}

/// All of them, with how often each is made; but none that is one word here
/// and the other there.
fn halves(f: &Func, weights: &[u32]) -> Vec<(u64, u32, u32, u32)> {
    let mut all: Vec<(u64, u32, u32, u32)> = Vec::new();
    for (b, weight) in f.blocks.iter().zip(weights) {
        all.extend(b.insts.iter().filter_map(|i| halved(f, i)).map(|(w, l, k)| (*weight as u64, w.0, l.0, k)));
    }
    let both = |h: &(u64, u32, u32, u32)| all.iter().any(|o| (o.1, o.2) == (h.1, h.2) && o.3 != h.3);
    all.iter().filter(|h| !both(h)).copied().collect()
}

/// An address that takes no more than loading an index register.
fn simple(f: &Func, addr: &Addr) -> bool {
    match (&addr.base, addr.index) {
        (Base::Global(_) | Base::Slot(_), None) => true,
        (Base::Global(_), Some((_, 1))) => in_reach_of_variable(addr.offset),
        (Base::Reg(p), None) => f.ty(*p) == IrTy::I16 && in_reach(addr.offset),
        _ => false,
    }
}

/// 32 bits at one and at the other have no byte in common, as far as that
/// shows: in different variables, or in one some way from each other.
fn apart(a: &Addr, b: &Addr) -> bool {
    if a.base == b.base && a.index == b.index {
        return (4..0x4000).contains(&(a.offset - b.offset).abs());
    }
    match (&a.base, &b.base) {
        (Base::Global(a), Base::Global(b)) => a != b,
        (Base::Global(_), Base::Slot(_)) | (Base::Slot(_), Base::Global(_)) => true,
        _ => false,
    }
}

/// The address of a 32-bit load whose only user, the next instruction, can
/// read each word where it is. Preparing the address must leave A and the
/// carry alone, in between the words.
fn long_in_place<'a>(f: &Func, load: &'a Inst, next: &[Inst], term: &Term) -> Option<&'a Addr> {
    let Inst::Load { dst, addr, volatile: false } = load else { return None };
    if f.ty(*dst) != IrTy::I32 {
        return None;
    }
    let is = |o: &Operand| *o == Operand::Reg(*dst);
    let one = |a: &Operand, b: &Operand| is(a) != is(b);
    // Another such load for the same instruction may be in between, if one
    // index register serves both.
    let (other, next) = match next {
        [second @ Inst::Load { .. }, rest @ ..] => (Some((long_in_place(f, second, rest, term)?, second.def()?)), rest.first()),
        _ => (None, next.first()),
    };
    if let Some((there, d)) = other {
        let (r, t) = (addr.regs(), there.regs());
        let both = next.map_or_else(|| term.uses(), |i| i.uses()).contains(&d);
        if !both || !r.is_empty() && !t.is_empty() && r != t || matches!(next, Some(Inst::Store { .. })) {
            return None;
        }
    }
    let takes = match next {
        Some(Inst::Bin { op: BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, a, b, .. }) => one(a, b),
        Some(Inst::Cmp { ty: IrTy::I32, a, b, .. }) => one(a, b),
        Some(Inst::AddWord { a, .. }) => is(a),
        // (To another variable, which the words cannot lie across; and with
        // one index at most.)
        Some(Inst::Store { addr: to, src, volatile: false, .. }) if is(src) => apart(addr, to) && (addr.index.is_none() || to.index.is_none()),
        None => matches!(term, Term::BrCmp { ty: IrTy::I32, a, b, .. } if one(a, b)),
        _ => false,
    };
    (simple(f, addr) && takes).then_some(addr)
}

/// The address of a far pointer in memory to which the next instruction adds
/// something: it does so from there.
fn pointer_in_place<'a>(f: &Func, load: &'a Inst, next: Option<&Inst>) -> Option<&'a Addr> {
    let Inst::Load { dst, addr, volatile: false } = load else { return None };
    let far = matches!((&addr.base, addr.index), (Base::Reg(_), None)) && in_reach(addr.offset);
    let added = matches!(next, Some(Inst::Lea { dst: to, addr }) if addr.base == Base::Reg(*dst) && f.ty(*to) == IrTy::Ptr);
    (f.ty(*dst) == IrTy::Ptr && added && (far || simple(f, addr))).then_some(addr)
}

fn in_index_home(homes: &[Home], v: u32) -> bool {
    matches!(homes[v as usize], Home::X | Home::Y)
}

/// allocate, with frame-slot accesses using X (`slot_x`, see
/// inst_uses_reg).
pub fn allocate_ext(f: &Func, dp_allowed: &[u8], clobber: &dyn Fn(&Callee) -> Vec<u8>, wants: Wants, frames: Frames) -> Alloc {
    let n = f.vregs.len();
    let uses = use_counts(f);
    let defs = def_counts(f);
    let lv = liveness(f);
    let is_param: Vec<bool> = {
        let mut v = vec![false; n];
        for r in f.param_regs.iter().flatten() {
            v[r.0 as usize] = true;
        }
        if let Some(r) = f.sret_reg {
            v[r.0 as usize] = true;
        }
        v
    };

    // 1. Forwarding and load folding.
    let mut forwarded = vec![false; n];
    let mut folded: Vec<Option<Addr>> = vec![None; n];
    let mut into: Vec<Option<Addr>> = vec![None; n];
    for (bi, b) in f.blocks.iter().enumerate() {
        let mut at_call = 0..0;
        for (k, inst) in b.insts.iter().enumerate() {
            if k >= at_call.end {
                let call = b.insts[k..].iter().position(|i| matches!(i, Inst::Call { .. })).map(|n| k + n);
                at_call = call.map_or(usize::MAX..usize::MAX, |c| pushed_from_memory(f, &b.insts, c, frames, &uses, &defs));
                if at_call.is_empty() {
                    // (Nothing more until that call is over.)
                    at_call = call.map_or(usize::MAX..usize::MAX, |c| c + 1..c + 1);
                }
            }
            let Some(d) = inst.def() else { continue };
            if uses[d.0 as usize] != 1 || defs[d.0 as usize] != 1 || is_param[d.0 as usize] || lv.live_out[bi].get(d.0) {
                continue;
            }
            if at_call.contains(&k) {
                if let Inst::Load { addr, .. } = inst {
                    if addr.regs().iter().all(|r| !forwarded[r.0 as usize]) {
                        folded[d.0 as usize] = Some(addr.clone());
                    }
                }
                continue;
            }
            if let Some(addr) = long_in_place(f, inst, &b.insts[k + 1..], &b.term).or_else(|| pointer_in_place(f, inst, b.insts.get(k + 1))) {
                if addr.regs().iter().all(|r| !forwarded[r.0 as usize]) {
                    folded[d.0 as usize] = Some(addr.clone());
                }
                continue;
            }
            if let (Inst::Bin { op: BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, .. } | Inst::AddWord { .. }, IrTy::I32) = (inst, f.ty(d)) {
                let Some(Inst::Store { addr, src, volatile: false, .. }) = b.insts.get(k + 1) else { continue };
                // What is read in place: from that same place or none of it.
                let read = b.insts[..k].iter().rev().map_while(|i| i.def().and_then(|r| folded[r.0 as usize].as_ref()));
                let fits = |from: &Addr| {
                    let (r, t) = (from.regs(), addr.regs());
                    let same = (&from.base, from.index, from.offset) == (&addr.base, addr.index, addr.offset);
                    same || apart(from, addr) && (r.is_empty() || t.is_empty() || r == t)
                };
                if *src == Operand::Reg(d) && simple(f, addr) && addr.regs().iter().all(|r| !forwarded[r.0 as usize]) && read.into_iter().all(fits) {
                    into[d.0 as usize] = Some(addr.clone());
                }
                continue;
            }
            if !defines_in_a(f, inst) {
                continue;
            }
            // A load feeding the second operand of the next instruction is
            // read in place there.
            if let Inst::Load { dst, addr, volatile: false } = inst {
                let t = f.ty(*dst);
                if matches!(t, IrTy::I8 | IrTy::I16) && addr.regs().iter().all(|r| !forwarded[r.0 as usize]) {
                    let is = |o: &Operand| o == &Operand::Reg(d);
                    // (Bytes are read as words, and compared as such only for
                    // being equal.)
                    let compares = |cc: &Cond, ty: &IrTy, a: &Operand, b: &Operand| {
                        *ty == t && is(b) && !is(a) && (t == IrTy::I16 || a.imm().is_none() && matches!(cc, Cond::Eq | Cond::Ne))
                    };
                    let second = match b.insts.get(k + 1) {
                        Some(Inst::Bin { op: BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, dst: bd, a, b: bb }) => {
                            is(bb) && !is(a) && f.ty(*bd) == t && (t == IrTy::I16 || a.imm().is_none())
                        }
                        Some(Inst::Cmp { cc, ty, a, b: bb, .. }) => compares(cc, ty, a, bb),
                        Some(_) => false,
                        None => matches!(&b.term, Term::BrCmp { cc, ty, a, b: bb, .. } if compares(cc, ty, a, bb)),
                    };
                    if second {
                        folded[d.0 as usize] = Some(addr.clone());
                        continue;
                    }
                }
            }
            let ok = match b.insts.get(k + 1) {
                // (Past a pointer that is read where it is.)
                Some(next) if pointer_in_place(f, next, b.insts.get(k + 2)).is_some_and(|at| !at.regs().contains(&d)) => accepts_a(f, &b.insts[k + 2], d),
                Some(next) => accepts_a(f, next, d),
                None => term_accepts_a(&b.term, d),
            };
            if ok {
                forwarded[d.0 as usize] = true;
            }
        }
    }

    // 2. Interference among the values that need homes.
    let needs: Vec<bool> = (0..n).map(|i| !forwarded[i] && folded[i].is_none() && into[i].is_none() && (uses[i] > 0 || is_param[i])).collect();
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
    let add_edge = |a: u32, b: u32, adj: &mut Vec<Vec<u32>>| {
        if a != b && !adj[a as usize].contains(&b) {
            adj[a as usize].push(b);
            adj[b as usize].push(a);
        }
    };
    let mut cross_call = vec![false; n];
    let mut forbid: Vec<Vec<u8>> = vec![Vec::new(); n];
    let weights = frequency(f);
    let halves = halves(f, &weights);
    let half_of = |i: &Inst, d: VReg| {
        let (w, l, _) = halved(f, i).filter(|h| halves.iter().any(|o| (o.1, o.2) == (h.0 .0, h.1 .0)))?;
        Some(if w == d { l.0 } else { w.0 })
    };
    let mut score = vec![0u64; n];
    for (bi, b) in f.blocks.iter().enumerate() {
        let after = live_after(f, &lv, bi);
        for (k, inst) in b.insts.iter().enumerate() {
            for u in inst.uses() {
                score[u.0 as usize] += weights[bi] as u64;
            }
            if let Some(d) = inst.def() {
                score[d.0 as usize] += weights[bi] as u64;
                if needs[d.0 as usize] {
                    // A copy and what it copies hold the same: only another
                    // write to one of them keeps them apart.
                    let same = copied(f, inst).map(|(_, s)| s.0).or_else(|| half_of(inst, d));
                    for o in after[k].iter() {
                        if needs[o as usize] && Some(o) != same {
                            add_edge(d.0, o, &mut adj);
                        }
                    }
                    // Multi-word results are written a word at a time: they
                    // must not share a home with an operand still being read.
                    let wide = words(f.ty(d)) == 2 || inst.uses().iter().any(|u| words(f.ty(*u)) == 2);
                    if wide {
                        // (Those of a load that is read in place are read here.)
                        let before = b.insts[..k].iter().rev().take_while(|p| p.def().is_some_and(|r| folded[r.0 as usize].is_some()));
                        for u in inst.uses().into_iter().chain(before.flat_map(|p| p.uses())) {
                            if needs[u.0 as usize] && Some(u.0) != same {
                                add_edge(d.0, u.0, &mut adj);
                            }
                        }
                    }
                }
            }
            if let Inst::Call { callee, .. } = inst {
                let words = clobber(callee);
                for o in after[k].iter() {
                    if Some(VReg(o)) != inst.def() {
                        cross_call[o as usize] = true;
                        for &wd in &words {
                            if !forbid[o as usize].contains(&wd) {
                                forbid[o as usize].push(wd);
                            }
                        }
                    }
                }
            }
            // Helpers the code generator calls (multiply, divide, variable
            // shifts) use only scratch; memcpy/memset loops likewise.
        }
        for u in b.term.uses() {
            score[u.0 as usize] += weights[bi] as u64;
        }
    }
    // Parameters and values live into the entry block interfere with each
    // other.
    let entry_live: Vec<u32> = lv.live_in[0].iter().chain((0..n as u32).filter(|&i| is_param[i as usize])).collect();
    for (i, &a) in entry_live.iter().enumerate() {
        for &b in &entry_live[i + 1..] {
            if needs[a as usize] && needs[b as usize] {
                add_edge(a, b, &mut adj);
            }
        }
    }

    // 2b. Index-register homes: loop counters and indexes that X or Y can
    // hold across their whole live range.
    let mut homes = vec![Home::None; n];
    {
        let mut index_use = vec![(0u64, 0u64); n]; // (score as Y, score as X)
        let mut near_base = vec![false; n];
        for (bi, b) in f.blocks.iter().enumerate() {
            for inst in &b.insts {
                let addr = match inst {
                    Inst::Load { addr, .. } | Inst::Store { addr, .. } => Some(addr),
                    _ => None,
                };
                if let Some(a) = addr {
                    if let (Base::Reg(p), None) = (&a.base, a.index) {
                        if f.ty(*p) == IrTy::I16 {
                            near_base[p.0 as usize] = true;
                            index_use[p.0 as usize].0 += weights[bi] as u64;
                            index_use[p.0 as usize].1 += weights[bi] as u64;
                        }
                    }
                    if let Some((i, 1)) = a.index {
                        let wgt = weights[bi] as u64;
                        match a.base {
                            Base::Reg(_) => index_use[i.0 as usize].0 += wgt,
                            _ => index_use[i.0 as usize].1 += wgt,
                        }
                    }
                }
                // Counters: v = v +/- 1.
                if let Inst::Bin { op: BinOp::Add | BinOp::Sub, dst, a: Operand::Reg(x), b: Operand::Imm(k) } = inst {
                    if dst == x && (k & 0xffff == 1 || k & 0xffff == 0xffff) {
                        index_use[dst.0 as usize].0 += weights[bi] as u64;
                        index_use[dst.0 as usize].1 += weights[bi] as u64;
                    }
                }
            }
        }
        let mentioned = mentions(f);
        let mut in_reg: Vec<(u32, IdxReg)> = Vec::new();
        for reg in [IdxReg::Y, IdxReg::X] {
            let mut cands: Vec<u32> = (0..n as u32)
                .filter(|&v| needs[v as usize] && matches!(f.ty(VReg(v)), IrTy::I8 | IrTy::I16) && !cross_call[v as usize])
                .filter(|&v| {
                    let (y, x) = index_use[v as usize];
                    if reg == IdxReg::Y {
                        y > 0
                    } else {
                        x > 0 || y > 0
                    }
                })
                .filter(|&v| homes[v as usize] == Home::None)
                .collect();
            cands.sort_by_key(|&v| {
                let (y, x) = index_use[v as usize];
                std::cmp::Reverse(if reg == IdxReg::Y { y * 2 + x } else { x * 2 + y })
            });
            for v in cands {
                let clash = in_reg.iter().any(|&(o, r2)| r2 == reg && adj[v as usize].contains(&o));
                if clash || !reg_free(f, &lv, VReg(v), &mentioned[v as usize], reg, (&homes, &folded), frames) {
                    continue;
                }
                homes[v as usize] = if reg == IdxReg::X { Home::X } else { Home::Y };
                in_reg.push((v, reg));
            }
        }
        // An index of a variable that found X taken may be in Y.
        let mut by_name = vec![0u64; n];
        for (bi, b) in f.blocks.iter().enumerate() {
            for (addr, zero) in b.insts.iter().filter_map(|i| match i {
                Inst::Load { addr, .. } => Some((addr, false)),
                Inst::Store { addr, src, .. } => Some((addr, src.imm() == Some(0))),
                _ => None,
            }) {
                if let Some((i, 1)) = addr.index {
                    if frames.reaches_by_y(&addr.base) && !zero {
                        by_name[i.0 as usize] += weights[bi] as u64;
                    }
                }
            }
        }
        let mut rest: Vec<u32> = (0..n as u32)
            .filter(|&v| by_name[v as usize] > 0 && needs[v as usize] && !cross_call[v as usize] && homes[v as usize] == Home::None)
            .filter(|&v| matches!(f.ty(VReg(v)), IrTy::I8 | IrTy::I16))
            .collect();
        rest.sort_by_key(|&v| std::cmp::Reverse(by_name[v as usize]));
        for v in rest {
            let clash = in_reg.iter().any(|&(o, r2)| r2 == IdxReg::Y && adj[v as usize].contains(&o));
            if !clash && reg_free(f, &lv, VReg(v), &mentioned[v as usize], IdxReg::Y, (&homes, &folded), frames) {
                homes[v as usize] = Home::Y;
                in_reg.push((v, IdxReg::Y));
            }
        }
        // X can do more (`stz abs,x`, `inc abs,x`): a near pointer that has Y
        // to itself is better off there.
        for v in (0..n as u32).filter(|&v| near_base[v as usize]) {
            let clash = in_reg.iter().any(|&(o, r2)| r2 == IdxReg::X && adj[v as usize].contains(&o));
            if homes[v as usize] == Home::Y && !clash && reg_free(f, &lv, VReg(v), &mentioned[v as usize], IdxReg::X, (&homes, &folded), frames) {
                homes[v as usize] = Home::X;
                in_reg.retain(|&(o, _)| o != v);
                in_reg.push((v, IdxReg::X));
            }
        }
    }

    // 3. Frame layout: parameter slots first.
    let mut off = 0u32;
    let mut param_offsets = Vec::new();
    for p in &f.params {
        param_offsets.push(off);
        off += match p {
            ParamKind::Scalar(t) => words(*t) * 2,
            ParamKind::Aggregate(sz) => sz.div_ceil(2) * 2,
        };
    }
    let sret_offset = if f.sret.is_some() {
        let o = off;
        off += 4;
        Some(o)
    } else {
        None
    };
    let spill_base = off;

    // 4. Colour: pointer bases and hot values first get direct page.
    let bases = pointer_bases(f);
    // The words a value would like best, with how often: where a callee wants
    // it as an argument, and where the other side of a copy is.
    let mut likes: Vec<Vec<(u8, u64)>> = vec![Vec::new(); n];
    let mut copies: Vec<(u64, u32, u32)> = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        for i in &b.insts {
            if let Some((d, s)) = copied(f, i).filter(|(d, s)| d != s) {
                copies.push((weights[bi] as u64, d.0, s.0));
            }
            if let Inst::Call { callee, args, .. } = i {
                for (k, a) in args.iter().enumerate() {
                    if let (Operand::Reg(r), Some(Home::Dp(d))) = (a, wants(callee, k)) {
                        likes[r.0 as usize].push((d, weights[bi] as u64));
                    }
                }
            }
        }
    }
    // Both sides of a copy become one value where nothing keeps them apart and
    // the whole still finds a direct-page word for sure.
    copies.sort_by_key(|c| std::cmp::Reverse(c.0));
    let mut group: Vec<u32> = (0..n as u32).collect();
    let mut members: Vec<Vec<u32>> = (0..n as u32).map(|v| vec![v]).collect();
    let in_index = |v: u32| matches!(homes[v as usize], Home::X | Home::Y);
    for &(_, d, s) in &copies {
        let (a, b) = (group[d as usize], group[s as usize]);
        if a == b || !needs[d as usize] || !needs[s as usize] || in_index(d) || in_index(s) || words(f.ty(VReg(d))) != words(f.ty(VReg(s))) {
            continue;
        }
        let apart = |x: &u32| adj[*x as usize].iter().any(|o| group[*o as usize] == b);
        if members[a as usize].iter().any(apart) {
            continue;
        }
        let mut around: Vec<u32> = Vec::new();
        let mut taken: Vec<u8> = Vec::new();
        for &m in members[a as usize].iter().chain(&members[b as usize]) {
            around.extend(adj[m as usize].iter().filter(|o| !in_index(**o)).map(|o| group[*o as usize]));
            taken.extend(&forbid[m as usize]);
        }
        around.sort_unstable();
        around.dedup();
        taken.sort_unstable();
        taken.dedup();
        let busy: u32 = around.iter().map(|o| words(f.ty(VReg(*o)))).sum();
        if busy as usize + taken.len() + words(f.ty(VReg(d))) as usize > dp_allowed.len() {
            continue;
        }
        let moved = std::mem::take(&mut members[b as usize]);
        for &m in &moved {
            group[m as usize] = a;
        }
        members[a as usize].extend(moved);
    }
    // Words and longs of which they are one: (the other, how often, where it
    // is from here).
    let related = |v: u32| {
        halves.iter().filter_map(move |&(n, w, l, k)| match () {
            _ if w == v => Some((l, n, -2 * k as i32)),
            _ if l == v => Some((w, n, 2 * k as i32)),
            _ => None,
        })
    };
    let partners = |v: u32| {
        copies.iter().filter_map(move |&(w, d, s)| {
            if d == v {
                Some((s, w))
            } else if s == v {
                Some((d, w))
            } else {
                None
            }
        })
    };
    // (The groups, then what found no word in one, by itself.)
    let all = |v: &[u32], of: &[u64]| v.iter().map(|&m| of[m as usize]).sum::<u64>();
    let mut order: Vec<Vec<u32>> = members.into_iter().filter(|m| m.iter().any(|&v| needs[v as usize])).collect();
    order.sort_by_key(|m| {
        let b = m.iter().map(|&v| bases[v as usize] as u64).max().unwrap_or(0);
        // (A long finds its place before its words do, which then share it.)
        let words: u64 = m.iter().flat_map(|&v| halves.iter().filter(move |h| h.2 == v)).map(|h| score[h.1 as usize]).max().unwrap_or(0);
        std::cmp::Reverse((b << 40) + all(m, &score).max(words + 1))
    });
    let mut queue: std::collections::VecDeque<Vec<u32>> = order.into();
    let mut dp_used: Vec<u8> = Vec::new();
    while let Some(vs) = queue.pop_front() {
        let v = vs[0];
        if in_index_home(&homes, v) {
            continue;
        }
        let t = f.ty(VReg(v));
        let w = words(t);
        let param_slot = f.param_regs.iter().position(|r| *r == Some(VReg(v)));
        {
            // Try direct page.
            // Precise: a neighbour's words.
            let mut busy: Vec<u8> = Vec::new();
            for &m in &vs {
                busy.extend(&forbid[m as usize]);
                for &o in &adj[m as usize] {
                    if let Home::Dp(d) = homes[o as usize] {
                        busy.push(d);
                        if words(f.ty(VReg(o))) == 2 {
                            busy.push(d + 2);
                        }
                    }
                }
            }
            // The two sides of a copy may share both words or none: with one
            // in common, the first word written is the second to be read.
            let half: Vec<u8> =
                vs.iter().flat_map(|&m| partners(m)).filter_map(|(p, _)| if let Home::Dp(d) = homes[p as usize] { Some(d) } else { None }).collect();
            let related: Vec<(u8, u64, i32)> = vs
                .iter()
                .flat_map(|&m| related(m))
                .filter_map(|(p, n, by)| if let Home::Dp(d) = homes[p as usize] { Some((d, n, by)) } else { None })
                .collect();
            let free = |d: u8| {
                if w == 2 && half.iter().any(|&h| h.abs_diff(d) == 2) {
                    return false;
                }
                // (A word is where it is in the long, or not in it.)
                if related.iter().any(|&(o, _, by)| o as i32 != d as i32 + by && if w == 1 { d == o || d == o + 2 } else { o == d || o == d + 2 }) {
                    return false;
                }
                let ok1 = dp_allowed.contains(&d) && !busy.contains(&d);
                if w == 1 {
                    ok1
                } else {
                    ok1 && dp_allowed.contains(&(d + 2)) && !busy.contains(&(d + 2))
                }
            };
            // A word that saves copies, else the first that no neighbour
            // would save copies with.
            let mut gain: Vec<(u8, u64)> = Vec::new();
            for &m in &vs {
                gain.extend(&likes[m as usize]);
                for (p, w) in partners(m) {
                    if let Home::Dp(d) = homes[p as usize] {
                        gain.push((d, w));
                    }
                }
            }
            gain.extend(related.iter().map(|&(o, n, by)| ((o as i32 - by) as u8, n)));
            let sum = |l: &[(u8, u64)], d: u8| l.iter().filter(|x| x.0 == d).map(|x| x.1).sum::<u64>();
            let loss = |d: u8| {
                let of = |o: &u32| if homes[*o as usize] == Home::None { sum(&likes[*o as usize], d) } else { 0 };
                vs.iter().flat_map(|m| &adj[*m as usize]).map(of).sum::<u64>()
            };
            let pick = dp_allowed
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, d)| free(d))
                .max_by_key(|&(k, d)| (sum(&gain, d) as i64 - loss(d) as i64, std::cmp::Reverse(k)));
            if let Some((_, d)) = pick {
                // A value used once and not in a loop is not worth a DP word
                // more than a frame word; take it anyway (DP is cheaper).
                for &m in &vs {
                    homes[m as usize] = Home::Dp(d);
                }
                if !dp_used.contains(&d) {
                    dp_used.push(d);
                }
                if w == 2 && !dp_used.contains(&(d + 2)) {
                    dp_used.push(d + 2);
                }
                continue;
            }
        }
        if vs.len() > 1 {
            for v in vs.into_iter().rev() {
                queue.push_front(vec![v]);
            }
            continue;
        }
        if let Some(pi) = param_slot {
            homes[v as usize] = Home::Frame(param_offsets[pi]);
            continue;
        }
        if f.sret_reg == Some(VReg(v)) {
            homes[v as usize] = Home::Frame(sret_offset.unwrap());
            continue;
        }
        // Frame words: lowest offset not used by an interfering neighbour.
        let mut busy: Vec<(u32, u32)> = Vec::new();
        for &o in &adj[v as usize] {
            if let Home::Frame(fo) = homes[o as usize] {
                busy.push((fo, fo + words(f.ty(VReg(o))) * 2));
            }
        }
        let sides: Vec<u32> = partners(v).filter_map(|(p, _)| if let Home::Frame(o) = homes[p as usize] { Some(o) } else { None }).collect();
        let related: Vec<(u32, i32)> = related(v).filter_map(|(p, _, by)| if let Home::Frame(o) = homes[p as usize] { Some((o, by)) } else { None }).collect();
        let clear = |s: u32, e: u32| !busy.iter().any(|&(b, n)| s < n && b < e);
        if let Some(&(o, by)) = related.iter().find(|&&(o, by)| w == 1 && clear((o as i32 - by) as u32, (o as i32 - by) as u32 + 2)) {
            homes[v as usize] = Home::Frame((o as i32 - by) as u32);
            continue;
        }
        let mut cand = spill_base;
        loop {
            let end = cand + w * 2;
            if let Some(&(o, _)) = related.iter().find(|&&(o, by)| o as i32 != cand as i32 + by && cand < o + 6 - 2 * w && o < end) {
                cand = o + 6 - 2 * w;
                continue;
            }
            if w == 2 && sides.iter().any(|&o| o.abs_diff(cand) == 2) {
                cand += 2;
                continue;
            }
            if let Some(&(_, e)) = busy.iter().find(|&&(s, e)| cand < e && s < end) {
                cand = e;
                continue;
            }
            break;
        }
        homes[v as usize] = Home::Frame(cand);
        off = off.max(cand + w * 2);
    }
    if checking() {
        check_homes(f, &lv, &needs, &homes);
    }
    // Parameters placed in DP or an index register are copied from their
    // slot at entry.
    let mut param_copies = Vec::new();
    for (pi, r) in f.param_regs.iter().enumerate() {
        if let Some(r) = r {
            if let Home::Dp(_) | Home::X | Home::Y = homes[r.0 as usize] {
                param_copies.push((param_offsets[pi], homes[r.0 as usize], f.ty(*r)));
            }
        }
    }
    if let (Some(r), Some(so)) = (f.sret_reg, sret_offset) {
        if let Home::Dp(_) = homes[r.0 as usize] {
            param_copies.push((so, homes[r.0 as usize], IrTy::Ptr));
        }
    }
    // 5. IR slots after the spills; a struct parameter's slot is its
    // parameter area (the caller or the ABI entry copied the bytes there).
    let mut slot_offsets = Vec::new();
    for (si, s) in f.slots.iter().enumerate() {
        if let Some(pi) = f.param_slots.iter().position(|p| *p == Some(SlotId(si as u32))) {
            slot_offsets.push(param_offsets[pi]);
            continue;
        }
        let a = s.align.clamp(1, 2);
        off = off.div_ceil(a) * a;
        slot_offsets.push(off);
        off += s.size;
    }
    let frame_size = off.div_ceil(2) * 2;
    let clean8 = clean8(f);
    Alloc { homes, forwarded, folded, into, clean8, uses, param_offsets, sret_offset, slot_offsets, frame_size, dp_used, param_copies }
}

/// `LOOMCC_CHECK_IR` also asks for a check of the homes.
fn checking() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LOOMCC_CHECK_IR").is_some())
}

/// Panics if a value is written over another that is still wanted: what an
/// instruction defines may share no word with what lives on after it, except,
/// after a copy, all words with what it copied; nor half its words with an operand.
fn check_homes(f: &Func, lv: &Liveness, needs: &[bool], homes: &[Home]) {
    let place = |v: u32| match homes[v as usize] {
        _ if !needs[v as usize] => None,
        Home::Dp(d) => Some((0, d as u32, words(f.ty(VReg(v))) * 2)),
        Home::Frame(o) => Some((1, o, words(f.ty(VReg(v))) * 2)),
        Home::X => Some((2, 0, 2)),
        Home::Y => Some((3, 0, 2)),
        Home::None => None,
    };
    let meet = |a: u32, b: u32| match (place(a), place(b)) {
        (Some((s, x, n)), Some((t, y, m))) => s == t && x < y + m && y < x + n,
        _ => false,
    };
    for (bi, b) in f.blocks.iter().enumerate() {
        let after = live_after(f, lv, bi);
        for (k, i) in b.insts.iter().enumerate() {
            let Some(VReg(d)) = i.def() else { continue };
            let of_long = |o: u32| {
                let at = |v: u32| place(v).map_or(0, |p| p.1);
                halved(f, i).is_some_and(|(w, l, k)| (d == w.0 && o == l.0 || d == l.0 && o == w.0) && at(w.0) == at(l.0) + 2 * k)
            };
            let same = |o: u32| copied(f, i).is_some_and(|(_, s)| s.0 == o) && place(d) == place(o) || of_long(o);
            let lost = after[k].iter().find(|&o| o != d && meet(d, o) && !same(o));
            let half = i.uses().into_iter().map(|u| u.0).find(|&u| meet(d, u) && place(d) != place(u) && words(f.ty(VReg(u))) == words(f.ty(VReg(d))));
            if let Some(o) = lost.or(half) {
                panic!("internal error: in {}, {} writes %{d} over %{o}", f.name, print_inst(f, i));
            }
        }
    }
}

/// For each register, the blocks that use or define it.
fn mentions(f: &Func) -> Vec<Vec<usize>> {
    let mut at = vec![Vec::new(); f.vregs.len()];
    for (bi, b) in f.blocks.iter().enumerate() {
        for r in b.insts.iter().flat_map(|i| i.uses().into_iter().chain(i.def())).chain(b.term.uses()) {
            let v: &mut Vec<usize> = &mut at[r.0 as usize];
            if v.last() != Some(&bi) {
                v.push(bi);
            }
        }
    }
    at
}

/// Can `v` live in `reg` from its definitions to its last uses?
/// `mentioned`: the blocks that use or define it (in order).
fn reg_free(f: &Func, lv: &Liveness, v: VReg, mentioned: &[usize], reg: IdxReg, (homes, folded): (&[Home], &[Option<Addr>]), frames: Frames) -> bool {
    f.blocks.iter().enumerate().all(|(bi, b)| {
        if !lv.live_out[bi].get(v.0) && mentioned.binary_search(&bi).is_err() {
            return true;
        }
        let mut live = lv.live_out[bi].get(v.0) || b.term.uses().contains(&v);
        if live && term_uses_reg(f, &b.term, reg) {
            return false;
        }
        for (k, inst) in b.insts.iter().enumerate().rev() {
            let defd = inst.def() == Some(v);
            // What a call pushes from memory it reads there, in its order.
            if matches!(inst, Inst::Call { .. }) {
                let read = b.insts[..k].iter().rev().take_while(|p| p.def().is_some_and(|d| folded[d.0 as usize].is_some()));
                let read: Vec<&Inst> = read.collect();
                if read.iter().any(|p| p.uses().contains(&v)) && read.iter().any(|p| inst_uses_reg(f, p, reg, v, homes, frames)) {
                    return false;
                }
            }
            let live_in = (live && !defd) || inst.uses().contains(&v);
            // Wide (32-bit/pointer) results written through X.
            if live_in && (inst_uses_reg(f, inst, reg, v, homes, frames) || defd && matches!(inst, Inst::Call { .. })) {
                return false;
            }
            live = live_in;
        }
        true
    })
}

/// 8-bit registers whose every definition leaves a zero high byte in the
/// 16-bit home (constants, compare results, masks, zero-extended shifts).
pub fn clean8(f: &Func) -> Vec<bool> {
    clean8_ext(f, false)
}

/// `clean_params`: 8-bit parameters arrive with a zero high byte (a frame
/// on the hardware stack masks them in its prologue).
pub fn clean8_ext(f: &Func, clean_params: bool) -> Vec<bool> {
    let n = f.vregs.len();
    let mut c: Vec<bool> = (0..n).map(|i| f.vregs[i] == IrTy::I8).collect();
    if !clean_params {
        for r in f.param_regs.iter().flatten() {
            c[r.0 as usize] = false;
        }
    }
    let op = |o: &Operand, c: &[bool]| match o {
        Operand::Imm(v) => (v & 0xffff) < 0x100,
        Operand::Reg(r) => c[r.0 as usize],
        _ => false,
    };
    loop {
        let mut changed = false;
        for b in &f.blocks {
            for i in &b.insts {
                let Some(d) = i.def() else { continue };
                if !c[d.0 as usize] {
                    continue;
                }
                let ok = match i {
                    Inst::Mov { src, .. } => op(src, &c),
                    Inst::Cmp { .. } => true,
                    Inst::Bin { op: BinOp::And, a, b, .. } => op(a, &c) || op(b, &c),
                    Inst::Bin { op: BinOp::Or | BinOp::Xor, a, b, .. } => op(a, &c) && op(b, &c),
                    Inst::Bin { op: BinOp::ShrU, .. } => true,
                    Inst::Conv { kind: ConvKind::Trunc, .. } => false,
                    _ => false,
                };
                if !ok {
                    c[d.0 as usize] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            return c;
        }
    }
}
