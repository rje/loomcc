//! Reuse of values: an expression or a load whose value some register still
//! holds on every way there becomes a copy of that register. A stored value
//! counts as loaded.
//!
//! The registers are not in SSA form, so this is a forward dataflow problem
//! over facts "this register holds this expression", which end when either
//! side changes.

use crate::licm::find_loops;
use crate::memory::*;
use loomcc_ir::*;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq, Hash)]
enum Expr {
    Load(IrTy, Addr),
    Bin(BinOp, IrTy, Operand, Operand),
    Un(UnOp, IrTy, Operand),
    Cmp(Cond, IrTy, IrTy, Operand, Operand),
    Conv(ConvKind, IrTy, IrTy, Operand),
    Lea(IrTy, Addr),
    Copy(IrTy, Operand),
}

impl Expr {
    fn reads(&self, r: VReg) -> bool {
        let is = |o: &Operand| *o == Operand::Reg(r);
        match self {
            Expr::Load(_, a) | Expr::Lea(_, a) => a.regs().contains(&r),
            Expr::Bin(_, _, a, b) | Expr::Cmp(_, _, _, a, b) => is(a) || is(b),
            Expr::Un(_, _, a) | Expr::Conv(_, _, _, a) | Expr::Copy(_, a) => is(a),
        }
    }
}

struct Fact {
    expr: Expr,
    holder: Operand,
}

/// What an instruction computes, if it may be computed once for all.
fn expr_of(f: &Func, i: &Inst, g: &Globals, roots: &Roots) -> Option<Expr> {
    Some(match i {
        Inst::Load { dst, addr, volatile: false } if usable(addr, g, roots) => Expr::Load(f.ty(*dst), addr.clone()),
        Inst::Bin { op, dst, a, b } => {
            let swap = op.commutative() && (a.imm().is_some() || matches!((a, b), (Operand::Reg(x), Operand::Reg(y)) if x > y));
            let (a, b) = if swap { (b, a) } else { (a, b) };
            Expr::Bin(*op, f.ty(*dst), a.clone(), b.clone())
        }
        Inst::Un { op, dst, a } => Expr::Un(*op, f.ty(*dst), a.clone()),
        Inst::Cmp { cc, ty, dst, a, b } => Expr::Cmp(*cc, *ty, f.ty(*dst), a.clone(), b.clone()),
        Inst::Conv { kind, dst, src, from } => Expr::Conv(*kind, *from, f.ty(*dst), src.clone()),
        Inst::Lea { dst, addr } => Expr::Lea(f.ty(*dst), addr.clone()),
        Inst::Mov { dst, src } if copy_fits(f, src, f.ty(*dst)) => Expr::Copy(f.ty(*dst), src.clone()),
        _ => return None,
    })
}

/// Can `o` stand wherever a register of type `t` does?
fn copy_fits(f: &Func, o: &Operand, t: IrTy) -> bool {
    match o {
        Operand::Reg(r) => f.ty(*r) == t,
        Operand::Imm(_) => t != IrTy::Ptr,
        _ => matches!(t, IrTy::Ptr | IrTy::I16),
    }
}

fn usable(a: &Addr, g: &Globals, roots: &Roots) -> bool {
    match roots.root(a) {
        Root::Global(n) => !g.shared.contains(n),
        Root::Slot(_) => true,
        // A register of the hardware, or a pointer.
        Root::Unknown => !matches!(a.base, Base::Abs(_)),
    }
}

type Set = Vec<u64>;

fn has(s: &Set, i: usize) -> bool {
    s[i / 64] >> (i % 64) & 1 != 0
}

fn minus(s: &mut Set, o: &Set) {
    s.iter_mut().zip(o).for_each(|(a, b)| *a &= !b);
}

struct Facts {
    all: Vec<Fact>,
    by_expr: HashMap<Expr, Vec<usize>>,
    /// The copies that a register may be.
    copies: Vec<Vec<usize>>,
    /// The facts that end when a register changes.
    by_reg: Vec<Set>,
    /// The loads of memory that can change at all.
    loads: Set,
    /// Those that a call, or waiting, may change.
    public: Set,
    /// By block and instruction: the fact it makes true.
    made: Vec<Vec<Option<usize>>>,
}

impl Facts {
    fn of(f: &Func, g: &Globals, roots: &Roots) -> Facts {
        let mut all: Vec<Fact> = Vec::new();
        let mut by_expr: HashMap<Expr, Vec<usize>> = HashMap::new();
        let mut made = Vec::new();
        for b in &f.blocks {
            let mut row = Vec::new();
            for i in &b.insts {
                let fact = match i {
                    Inst::Store { addr, src, ty, volatile: false } if usable(addr, g, roots) => {
                        let src = match src {
                            Operand::Imm(v) => Operand::Imm(ty.zext(*v)),
                            o => o.clone(),
                        };
                        copy_fits(f, &src, *ty).then_some((Expr::Load(*ty, addr.clone()), src))
                    }
                    _ => match (expr_of(f, i, g, roots), i.def()) {
                        (Some(e), Some(d)) if !e.reads(d) => Some((e, Operand::Reg(d))),
                        _ => None,
                    },
                };
                row.push(fact.map(|(expr, holder)| {
                    let same = by_expr.entry(expr.clone()).or_default();
                    match same.iter().find(|&&k| all[k].holder == holder) {
                        Some(&k) => k,
                        None => {
                            same.push(all.len());
                            all.push(Fact { expr, holder });
                            all.len() - 1
                        }
                    }
                }));
            }
            made.push(row);
        }
        let words = all.len().div_ceil(64);
        let set = |p: &dyn Fn(&Fact) -> bool| {
            let mut s = vec![0u64; words];
            for (k, x) in all.iter().enumerate() {
                if p(x) {
                    s[k / 64] |= 1 << (k % 64);
                }
            }
            s
        };
        let changes = |a: &Addr| !matches!(roots.root(a), Root::Global(n) if g.constant.contains(n));
        let loads = set(&|x| matches!(&x.expr, Expr::Load(_, a) if changes(a)));
        let public = set(&|x| matches!(&x.expr, Expr::Load(_, a) if changes(a) && !roots.private(roots.root(a))));
        let mut copies = vec![Vec::new(); f.vregs.len()];
        for (k, x) in all.iter().enumerate() {
            if let (Expr::Copy(..), Some(r)) = (&x.expr, x.holder.reg()) {
                copies[r.0 as usize].push(k);
            }
        }
        let mut by_reg = vec![vec![0u64; words]; f.vregs.len()];
        for (k, x) in all.iter().enumerate() {
            let regs = match &x.expr {
                Expr::Load(_, a) | Expr::Lea(_, a) => a.regs(),
                Expr::Bin(_, _, a, b) | Expr::Cmp(_, _, _, a, b) => a.reg().into_iter().chain(b.reg()).collect(),
                Expr::Un(_, _, a) | Expr::Conv(_, _, _, a) | Expr::Copy(_, a) => a.reg().into_iter().collect(),
            };
            for r in regs.into_iter().chain(x.holder.reg()) {
                by_reg[r.0 as usize][k / 64] |= 1 << (k % 64);
            }
        }
        Facts { all, by_expr, copies, by_reg, loads, public, made }
    }

    /// The facts after an instruction, from those before it.
    fn step(&self, i: &Inst, made: Option<usize>, roots: &Roots, s: &mut Set) {
        match i {
            Inst::Call { .. } => minus(s, &self.public),
            // Hardware may write memory (DMA), and who polls it waits.
            Inst::Load { volatile: true, .. } | Inst::Store { volatile: true, .. } => minus(s, &self.public),
            _ => {}
        }
        if let Some((a, w)) = written(i) {
            for word in 0..s.len() {
                let mut bits = s[word] & self.loads[word];
                while bits != 0 {
                    let k = word * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if let Expr::Load(ty, b) = &self.all[k].expr {
                        if roots.overlap(a, w, b, ty.size()) {
                            s[word] &= !(1 << (k % 64));
                        }
                    }
                }
            }
        }
        if let Some(d) = i.def() {
            minus(s, &self.by_reg[d.0 as usize]);
        }
        if let Some(k) = made {
            s[k / 64] |= 1 << (k % 64);
        }
    }
}

pub fn reuse_values(f: &mut Func, g: &Globals) -> bool {
    let roots = Roots::of(f);
    let facts = Facts::of(f, g, &roots);
    if facts.all.is_empty() {
        return false;
    }
    let n = f.blocks.len();
    let preds = f.preds();
    let mut waiting = vec![false; n];
    for l in find_loops(f) {
        waiting[l.header] |= waits(f, &l);
    }
    let words = facts.all.len().div_ceil(64);
    let enter = |b: usize, out: &[Option<Set>]| -> Set {
        let mut s: Option<Set> = None;
        for p in &preds[b] {
            if let Some(o) = &out[p.0 as usize] {
                match &mut s {
                    None => s = Some(o.clone()),
                    Some(s) => s.iter_mut().zip(o).for_each(|(a, b)| *a &= b),
                }
            }
        }
        let mut s = if b == 0 { vec![0; words] } else { s.unwrap_or_else(|| vec![0; words]) };
        if waiting[b] {
            minus(&mut s, &facts.public);
        }
        s
    };
    // `None`: not reached yet, which holds nothing back.
    let mut out: Vec<Option<Set>> = vec![None; n];
    let mut order = reverse_postorder(f);
    loop {
        let mut changed = false;
        for &b in &order {
            let mut s = enter(b, &out);
            for (i, m) in f.blocks[b].insts.iter().zip(&facts.made[b]) {
                facts.step(i, *m, &roots, &mut s);
            }
            if out[b].as_ref() != Some(&s) {
                out[b] = Some(s);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    order.sort_unstable();
    let mut did = false;
    for b in order {
        let mut s = enter(b, &out);
        for k in 0..f.blocks[b].insts.len() {
            let i = f.blocks[b].insts[k].clone();
            if let (Some(e), Some(d), false) = (expr_of(f, &i, g, &roots), i.def(), matches!(i, Inst::Mov { .. })) {
                let held = facts.by_expr.get(&e).and_then(|ks| ks.iter().find(|&&k| has(&s, k)));
                if let Some(&h) = held {
                    f.blocks[b].insts[k] = Inst::Mov { dst: d, src: facts.all[h].holder.clone() };
                    did = true;
                }
            }
            // (An index stays a register whatever it is a copy of.)
            let was = f.blocks[b].insts[k].clone();
            did |= replace_copies(&facts, &s, |m| f.blocks[b].insts[k].map_uses(m)) && f.blocks[b].insts[k] != was;
            facts.step(&i, facts.made[b][k], &roots, &mut s);
        }
        did |= replace_copies(&facts, &s, |m| f.blocks[b].term.map_uses(m));
    }
    did
}

/// Puts what was copied in the place of the copies.
fn replace_copies(facts: &Facts, s: &Set, map: impl FnOnce(&mut dyn FnMut(VReg) -> Operand)) -> bool {
    let mut did = false;
    map(&mut |r| match facts.copies[r.0 as usize].iter().find(|&&k| has(s, k)).map(|&k| &facts.all[k].expr) {
        Some(Expr::Copy(_, o)) => {
            did = true;
            o.clone()
        }
        _ => Operand::Reg(r),
    });
    did
}

fn reverse_postorder(f: &Func) -> Vec<usize> {
    let mut seen = vec![false; f.blocks.len()];
    let mut post = Vec::new();
    let mut stack = vec![(0usize, 0usize)];
    seen[0] = true;
    while let Some((b, k)) = stack.pop() {
        match f.blocks[b].term.succs().get(k) {
            Some(s) => {
                stack.push((b, k + 1));
                if !std::mem::replace(&mut seen[s.0 as usize], true) {
                    stack.push((s.0 as usize, 0));
                }
            }
            None => post.push(b),
        }
    }
    post.reverse();
    post
}
