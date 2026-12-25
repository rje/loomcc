//! What memory holds and who may change it: the facts that let a load be
//! moved, reused or left out.

use crate::copy::{dominates, dominators};
use crate::licm::Loop;
use loomcc_ir::*;
use std::collections::{HashMap, HashSet};

/// What the whole program says about its global variables.
#[derive(Clone, Debug, Default)]
pub struct Globals {
    /// Tables in ROM.
    pub constant: HashSet<String>,
    /// Variables that change while main-line code runs: an interrupt handler
    /// writes them, or they belong to code outside the program (PVSnesLib's
    /// `vblank_flag` is one). Few SNES programs declare these `volatile`.
    pub shared: HashSet<String>,
}

impl Globals {
    pub fn of(m: &Module) -> Globals {
        let mut g = Globals::default();
        for v in &m.globals {
            match (&v.init, v.section) {
                (_, Section::Rodata) => g.constant.insert(v.name.clone()),
                (None, _) => g.shared.insert(v.name.clone()),
                _ => false,
            };
        }
        for f in interrupt_code(m) {
            let roots = Roots::of(f);
            for i in f.blocks.iter().flat_map(|b| &b.insts) {
                if let Some((addr, _)) = written(i) {
                    if let Root::Global(n) = roots.root(addr) {
                        g.shared.insert(n.to_string());
                    }
                }
                // Its address goes somewhere: to a helper that writes there.
                let mut given = |o: &Operand| {
                    if let Operand::Global(n, _) = o {
                        g.shared.insert(n.clone());
                    }
                };
                match i {
                    Inst::Call { args, sret, .. } => {
                        args.iter().for_each(&mut given);
                        if let Some(Addr { base: Base::Global(n), .. }) = sret {
                            given(&Operand::Global(n.clone(), 0));
                        }
                    }
                    Inst::Store { src, .. } | Inst::Mov { src, .. } => given(src),
                    Inst::Lea { addr: Addr { base: Base::Global(n), .. }, .. } => given(&Operand::Global(n.clone(), 0)),
                    _ => {}
                }
            }
        }
        g.shared.retain(|n| !g.constant.contains(n));
        g
    }
}

/// The interrupt handlers and what they may call.
fn interrupt_code(m: &Module) -> Vec<&Func> {
    let index: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let mut seen: Vec<bool> = m.funcs.iter().map(|f| f.interrupt).collect();
    let mut stack: Vec<usize> = (0..seen.len()).filter(|&i| seen[i]).collect();
    let mut out = Vec::new();
    while let Some(v) = stack.pop() {
        out.push(&m.funcs[v]);
        for i in m.funcs[v].blocks.iter().flat_map(|b| &b.insts) {
            let Inst::Call { callee, .. } = i else { continue };
            let to: Vec<usize> = match callee {
                Callee::Direct(n) => index.get(n.as_str()).copied().into_iter().collect(),
                Callee::Indirect(_) => (0..m.funcs.len()).filter(|&j| m.funcs[j].address_taken).collect(),
            };
            for j in to {
                if !std::mem::replace(&mut seen[j], true) {
                    stack.push(j);
                }
            }
        }
    }
    out
}

/// The memory an instruction writes, but for calls.
pub fn written(i: &Inst) -> Option<(&Addr, u32)> {
    match i {
        Inst::Store { addr, ty, .. } => Some((addr, ty.size())),
        Inst::Memcpy { dst, size, .. } | Inst::Memset { dst, size, .. } => Some((dst, *size)),
        _ => None,
    }
}

/// The object an address lies in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Root<'a> {
    Global(&'a str),
    Slot(SlotId),
    Unknown,
}

/// Where the pointers of a function come from.
pub struct Roots {
    /// The global or slot whose address a register was made from.
    reg: Vec<Option<Base>>,
    /// Slots whose address goes anywhere but into a load or a store.
    escaped: Vec<bool>,
}

impl Roots {
    pub fn of(f: &Func) -> Roots {
        let defs = crate::copy::def_counts(f);
        let mut from: Vec<Option<Base>> = vec![None; f.vregs.len()];
        let mut escaped = vec![false; f.slots.len()];
        let mut leak = |o: &Operand| {
            if let Operand::Slot(s, _) = o {
                escaped[s.0 as usize] = true;
            }
        };
        for b in &f.blocks {
            for i in &b.insts {
                let base = match i {
                    Inst::Lea { addr, .. } => {
                        if let Base::Slot(s) = addr.base {
                            leak(&Operand::Slot(s, 0));
                        }
                        Some(addr.base.clone())
                    }
                    Inst::Mov { src, .. } => {
                        leak(src);
                        base_of(src)
                    }
                    Inst::Bin { op: BinOp::Add | BinOp::Sub, a, b, .. } => {
                        leak(a);
                        leak(b);
                        base_of(a)
                    }
                    Inst::Bin { a, b, .. } | Inst::Cmp { a, b, .. } => {
                        leak(a);
                        leak(b);
                        None
                    }
                    Inst::Un { a: src, .. } | Inst::Conv { src, .. } | Inst::Store { src, .. } => {
                        leak(src);
                        None
                    }
                    Inst::Call { callee, args, sret, .. } => {
                        if let Callee::Indirect(o) = callee {
                            leak(o);
                        }
                        args.iter().for_each(&mut leak);
                        if let Some(Addr { base: Base::Slot(s), .. }) = sret {
                            leak(&Operand::Slot(*s, 0));
                        }
                        None
                    }
                    _ => None,
                };
                if let (Some(d), Some(base)) = (i.def(), base) {
                    if defs[d.0 as usize] == 1 && matches!(f.ty(d), IrTy::Ptr | IrTy::I16) {
                        from[d.0 as usize] = Some(base);
                    }
                }
            }
            match &b.term {
                Term::Br { cond: o, .. } | Term::Switch { val: o, .. } | Term::Ret(Some(o)) => leak(o),
                Term::BrCmp { a, b, .. } => {
                    leak(a);
                    leak(b);
                }
                _ => {}
            }
        }
        // Follow registers to the object, a bounded number of steps: with one
        // definition each they cannot go round in a circle that matters.
        let mut reg = from.clone();
        for r in &mut reg {
            for _ in 0..16 {
                match r {
                    Some(Base::Reg(p)) => *r = from[p.0 as usize].clone(),
                    _ => break,
                }
            }
            if !matches!(r, Some(Base::Global(_) | Base::Slot(_))) {
                *r = None;
            }
        }
        Roots { reg, escaped }
    }

    pub fn root<'a>(&'a self, a: &'a Addr) -> Root<'a> {
        let base = match &a.base {
            Base::Reg(r) => self.reg[r.0 as usize].as_ref(),
            b => Some(b),
        };
        match base {
            Some(Base::Global(n)) => Root::Global(n),
            Some(Base::Slot(s)) => Root::Slot(*s),
            _ => Root::Unknown,
        }
    }

    /// Only the loads and stores of this function that name it reach it.
    pub fn private(&self, r: Root) -> bool {
        matches!(r, Root::Slot(s) if !self.escaped[s.0 as usize])
    }

    /// May writing `w` bytes at `a` change the `n` bytes at `b`? The registers
    /// in the two addresses have the same values at both places.
    pub fn overlap(&self, a: &Addr, w: u32, b: &Addr, n: u32) -> bool {
        if a.base == b.base && a.index == b.index {
            // Offsets are added in sixteen bits.
            let d = (b.offset - a.offset) & 0xffff;
            return d < w as i64 || 0x1_0000 - d < n as i64;
        }
        match (self.root(a), self.root(b)) {
            (Root::Unknown, r) | (r, Root::Unknown) => !self.private(r),
            (x, y) => x == y,
        }
    }
}

fn base_of(o: &Operand) -> Option<Base> {
    match o {
        Operand::Reg(r) => Some(Base::Reg(*r)),
        Operand::Global(n, _) => Some(Base::Global(n.clone())),
        Operand::Slot(s, _) => Some(Base::Slot(*s)),
        Operand::Imm(_) => None,
    }
}

/// Does the loop only wait, each pass doing what the one before did unless
/// something else changes memory (`while (!ready) ;`)? Its loads must stay in
/// it, `volatile` or not: with them outside it would never end.
pub fn waits(f: &Func, l: &Loop) -> bool {
    let insts = || l.body.iter().flat_map(|&b| f.blocks[b].insts.iter().enumerate().map(move |(k, i)| (b, k, i)));
    if insts().any(|(_, _, i)| matches!(i, Inst::Call { .. }) || written(i).is_some()) {
        return false;
    }
    let mut defs: HashMap<VReg, Vec<(usize, usize)>> = HashMap::new();
    for (b, k, i) in insts() {
        if let Some(d) = i.def() {
            defs.entry(d).or_default().push((b, k));
        }
    }
    let idom = dominators(f);
    // Set in this pass wherever it is read, or not set in the loop at all.
    let fresh = |r: VReg, b: usize, k: usize| {
        let at = |&(db, dk): &(usize, usize)| if db == b { dk < k } else { dominates(&idom, db, b) };
        defs.get(&r).is_none_or(|d| d.iter().any(at))
    };
    insts().all(|(b, k, i)| i.uses().iter().all(|&r| fresh(r, b, k)))
        && l.body.iter().all(|&b| f.blocks[b].term.uses().iter().all(|&r| fresh(r, b, usize::MAX)))
}
