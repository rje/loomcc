//! Work only where its result is wanted.
//!
//! `struct enemy *e = &enemies[i];` stands at the top of a loop whose passes
//! mostly end at `if (!e->kind) continue;`. What is computed for the rest of
//! the pass moves down to it.

use crate::copy::{def_counts, dominates, dominators};
use crate::licm::find_loops;
use crate::memory::{written, Roots};
use loomcc_ir::*;

fn movable(i: &Inst) -> bool {
    match i {
        Inst::Bin { op, .. } => !matches!(op, BinOp::DivS | BinOp::DivU | BinOp::RemS | BinOp::RemU),
        Inst::Mov { .. } | Inst::Un { .. } | Inst::MulWide { .. } | Inst::AddWord { .. } | Inst::Cmp { .. } | Inst::Conv { .. } | Inst::Lea { .. } => true,
        _ => false,
    }
}

pub fn sink(f: &mut Func) -> bool {
    let (defs, idom) = (def_counts(f), dominators(f));
    let loops = find_loops(f);
    let n = f.blocks.len();
    // Where each register is read and set.
    let mut readers = vec![vec![]; f.vregs.len()];
    let mut setters = vec![vec![]; f.vregs.len()];
    for (b, block) in f.blocks.iter().enumerate() {
        for i in &block.insts {
            i.uses().iter().for_each(|u| readers[u.0 as usize].push(b));
            if let Some(d) = i.def() {
                setters[d.0 as usize].push(b);
            }
        }
        block.term.uses().iter().for_each(|u| readers[u.0 as usize].push(b));
    }
    // What can be reached from `from` before `to`, without `from` again.
    let between = |from: usize, to: usize| {
        let mut seen = vec![false; n];
        let mut todo: Vec<usize> = f.blocks[from].term.succs().iter().map(|s| s.0 as usize).collect();
        while let Some(x) = todo.pop() {
            if x != from && x != to && !std::mem::replace(&mut seen[x], true) {
                todo.extend(f.blocks[x].term.succs().iter().map(|s| s.0 as usize));
            }
        }
        seen
    };
    for b in (0..n).filter(|&b| idom[b].is_some() && f.blocks[b].term.succs().len() > 1) {
        for k in (0..f.blocks[b].insts.len()).rev() {
            let i = &f.blocks[b].insts[k];
            let Some(d) = i.def() else { continue };
            let wanted = &readers[d.0 as usize];
            if !movable(i) || defs[d.0 as usize] != 1 || wanted.is_empty() || wanted.contains(&b) {
                continue;
            }
            // The last block that all readers are behind.
            let Some(mut to) = wanted.iter().copied().find(|&w| idom[w].is_some()) else { continue };
            while !wanted.iter().all(|&w| dominates(&idom, to, w)) {
                to = idom[to].unwrap();
            }
            if to == b || !dominates(&idom, b, to) {
                continue;
            }
            // Not into a loop.
            while loops.iter().any(|l| l.body.contains(&to) && !l.body.contains(&b)) {
                to = idom[to].unwrap();
            }
            if to == b {
                continue;
            }
            // One word often stays in a register up to where it is read, if made
            // just before: it moves only if what it is made of is kept anyway.
            let uses = i.uses();
            let kept = |u: &VReg| readers[u.0 as usize].iter().any(|&r| dominates(&idom, to, r));
            let lost = uses.iter().filter(|u| !kept(u)).count();
            let handed = k > 0 && f.blocks[b].insts[k - 1].def().is_some_and(|p| uses.contains(&p));
            if f.ty(d).size() <= 2 && (lost > 1 || lost == 1 && handed) {
                continue;
            }
            // That must still be there.
            if uses.iter().any(|&u| f.blocks[b].insts[k + 1..].iter().any(|o| o.def() == Some(u))) {
                continue;
            }
            if uses.iter().any(|u| defs[u.0 as usize] > 1) {
                let way = between(b, to);
                if uses.iter().any(|u| setters[u.0 as usize].iter().any(|&s| way[s])) {
                    continue;
                }
            }
            let i = f.blocks[b].insts.remove(k);
            f.blocks[to].insts.insert(0, i);
            return true;
        }
    }
    false
}

/// A 32-bit load goes down to its only user in the block, which can then read
/// the words where they are; two loads for one operation stand in its order.
pub fn long_loads(f: &mut Func) {
    let defs = def_counts(f);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let roots = Roots::of(f);
    for b in 0..f.blocks.len() {
        for k in (0..f.blocks[b].insts.len()).rev() {
            let block = &f.blocks[b];
            let Inst::Load { dst, addr, volatile: false } = &block.insts[k] else { continue };
            let ty = f.ty(*dst);
            if !matches!(ty, IrTy::I32 | IrTy::Ptr) || defs[dst.0 as usize] != 1 || uses[dst.0 as usize] != 1 {
                continue;
            }
            let regs = addr.regs();
            let stays = |i: &Inst| {
                let same = !i.def().is_some_and(|d| regs.contains(&d));
                same && match i {
                    Inst::Call { .. } => false,
                    _ => written(i).is_none_or(|(to, n)| !roots.overlap(addr, 4, to, n)),
                }
            };
            let mut to = k + 1;
            while to < block.insts.len() && !block.insts[to].uses().contains(dst) && stays(&block.insts[to]) {
                to += 1;
            }
            let there = match block.insts.get(to) {
                Some(Inst::Bin { op: BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, a, b, .. } | Inst::Cmp { a, b, .. }) => {
                    [a, b].contains(&&Operand::Reg(*dst))
                }
                Some(Inst::AddWord { a, .. }) => *a == Operand::Reg(*dst),
                Some(Inst::Store { src, .. }) if ty == IrTy::I32 => *src == Operand::Reg(*dst),
                Some(Inst::Lea { addr, .. }) => addr.base == Base::Reg(*dst),
                Some(_) => false,
                None => matches!(&block.term, Term::BrCmp { a, b, .. } if [a, b].contains(&&Operand::Reg(*dst))),
            };
            // (Before a load for the same instruction.)
            let user = block.insts.get(to).map_or_else(|| block.term.uses(), |i| i.uses());
            if to > k + 1 && matches!(&block.insts[to - 1], Inst::Load { dst: d, .. } if f.ty(*d) == IrTy::I32 && user.contains(d)) {
                to -= 1;
            }
            if there && to > k + 1 {
                let i = f.blocks[b].insts.remove(k);
                f.blocks[b].insts.insert(to - 1, i);
            }
        }
    }
}

/// `m & table[i]`, both from memory: first the one whose index is scaled in
/// A, so that the other can be read in place by the operation.
pub fn order_loads(f: &mut Func) {
    let defs = def_counts(f);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let once = |r: &VReg| defs[r.0 as usize] == 1 && uses[r.0 as usize] == 1;
    // A byte in a word whose upper half does not matter: the word there. (The
    // 65816 reads a word for a byte anyway.)
    for b in &mut f.blocks {
        for k in (1..b.insts.len()).rev() {
            let Inst::Conv { kind: ConvKind::Any, dst, src: Operand::Reg(x), .. } = b.insts[k] else { continue };
            let from = b.insts[..k].iter().rposition(|i| i.def() == Some(x));
            let Some(Inst::Load { dst: to, addr, volatile: false }) = from.map(|j| &mut b.insts[j]) else { continue };
            if once(&x) && defs[dst.0 as usize] == 1 && !matches!(addr.base, Base::Abs(_)) {
                *to = dst;
                b.insts.remove(k);
            }
        }
    }
    let scaled = |a: &Addr| a.index.is_some_and(|(_, s)| s != 1);
    for b in &mut f.blocks {
        for k in 2..b.insts.len() {
            let [Inst::Load { dst: x, addr: p, volatile: false }, Inst::Load { dst: y, addr: q, volatile: false }, Inst::Bin { op, a, b: other, .. }] =
                &mut b.insts[k - 2..=k]
            else {
                continue;
            };
            let both = (&*a, &*other) == (&Operand::Reg(*x), &Operand::Reg(*y));
            if both && op.commutative() && once(x) && once(y) && scaled(q) && !scaled(p) && f.vregs[x.0 as usize].size() <= 2 {
                std::mem::swap(a, other);
                b.insts.swap(k - 2, k - 1);
            }
        }
    }
}
