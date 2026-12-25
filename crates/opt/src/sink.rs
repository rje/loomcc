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
    let succs: Vec<Vec<usize>> = f.blocks.iter().map(|b| b.term.succs().iter().map(|s| s.0 as usize).collect()).collect();
    let mut preds = vec![vec![]; n];
    succs.iter().enumerate().for_each(|(b, to)| to.iter().for_each(|&s| preds[s].push(b)));
    // What lies on a way from `from` to `to`, without `from` again.
    let between = |from: usize, to: usize| {
        let reached = |start: usize, next: &[Vec<usize>]| {
            let mut seen = vec![false; n];
            let mut todo = next[start].clone();
            while let Some(x) = todo.pop() {
                if x != from && x != to && !std::mem::replace(&mut seen[x], true) {
                    todo.extend(&next[x]);
                }
            }
            seen
        };
        let (after, before) = (reached(from, &succs), reached(to, &preds));
        after.into_iter().zip(before).map(|(a, b)| a && b).collect::<Vec<bool>>()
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

/// `width = 0; base = 10; if (c != '%') { put(c); continue; }`: what only one
/// side of a branch wants is done on that side, also for variables that are
/// set elsewhere too.
pub fn to_one_side(f: &mut Func) {
    let mut live = crate::dce::Live::of(f);
    let idom = dominators(f);
    for b in 0..f.blocks.len() {
        let &[one, other] = &f.blocks[b].term.succs()[..] else { continue };
        if one == other {
            continue;
        }
        let asked = f.blocks[b].term.uses();
        // (The way back to the head of a loop stays without code of its own.)
        let back = [one, other].map(|s| dominates(&idom, s.0 as usize, b));
        let mut moved: [Vec<Inst>; 2] = [vec![], vec![]];
        for k in (0..f.blocks[b].insts.len()).rev() {
            let (i, rest) = (&f.blocks[b].insts[k], &f.blocks[b].insts[k + 1..]);
            let Some(d) = i.def().filter(|d| movable(i) && !asked.contains(d)) else { continue };
            let uses = i.uses();
            if rest.iter().any(|o| o.uses().contains(&d) || o.def().is_some_and(|o| o == d || uses.contains(&o))) {
                continue;
            }
            // (What has been moved is not in `live`.)
            let wanted = |s: usize| live.at([one, other][s], d) || moved[s].iter().any(|i| i.uses().contains(&d));
            let side = match (wanted(0), wanted(1)) {
                (true, false) => 0,
                (false, true) => 1,
                _ => continue,
            };
            if !back[side] && uses.iter().all(|r| live.at([one, other][side], *r)) {
                let i = f.blocks[b].insts.remove(k);
                moved[side].insert(0, i);
            }
        }
        for (side, insts) in [one, other].into_iter().zip(moved) {
            if insts.is_empty() {
                continue;
            }
            if side.0 != 0 && f.preds()[side.0 as usize].len() == 1 {
                f.blocks[side.0 as usize].insts.splice(0..0, insts);
            } else {
                let new = BlockId(f.blocks.len() as u32);
                let place = f.blocks[side.0 as usize].place;
                f.blocks.push(Block { insts, term: Term::Jmp(side), place });
                f.blocks[b].term.succs_mut().into_iter().filter(|s| **s == side).for_each(|s| *s = new);
            }
            live = crate::dce::Live::of(f);
        }
    }
}

/// `if (enemy[i].life) ... life - 1`: the test has the number in A, and what
/// comes behind it reads it again. To keep it costs a store each time, also
/// where the test says no.
pub fn read_again(f: &mut Func) {
    let defs = def_counts(f);
    let (roots, preds, loops) = (Roots::of(f), f.preds(), find_loops(f));
    let inside = |b: usize| loops.iter().filter(|l| l.body.contains(&b)).count();
    let live = crate::dce::Live::of(f);
    let mut readers = vec![vec![]; f.vregs.len()];
    for (b, block) in f.blocks.iter().enumerate() {
        block.insts.iter().enumerate().for_each(|(k, i)| i.uses().iter().for_each(|r| readers[r.0 as usize].push((b, k))));
        block.term.uses().iter().for_each(|r| readers[r.0 as usize].push((b, usize::MAX)));
    }
    let mut found = vec![];
    for b in 0..f.blocks.len() {
        for (k, i) in f.blocks[b].insts.iter().enumerate() {
            let Inst::Load { dst, addr, volatile: false } = i else { continue };
            let near = match addr.base {
                Base::Global(_) => true,
                Base::Reg(p) => f.ty(p) == IrTy::I16,
                _ => false,
            };
            let next = if k + 1 == f.blocks[b].insts.len() { usize::MAX } else { k + 1 };
            let [first, rest @ ..] = &readers[dst.0 as usize][..] else { continue };
            if *first != (b, next)
                || rest.is_empty()
                || rest.len() > 3
                || f.ty(*dst).size() > 2
                || defs[dst.0 as usize] != 1
                || !near
                || addr.index.is_some_and(|(_, s)| s != 1)
            {
                continue;
            }
            if f.blocks[b].term.succs().len() < 2 {
                continue;
            }
            let regs = addr.regs();
            // Readers behind it, in blocks that are only reached from here.
            let again = |&(x, n): &(usize, usize)| {
                let mut way = vec![x];
                while way.last() != Some(&b) && way.len() < 6 {
                    let [p] = preds[*way.last().unwrap()][..] else { break };
                    way.push(p.0 as usize);
                }
                if x == b || way.last() != Some(&b) || inside(x) > inside(b) {
                    return false;
                }
                let same = |i: &Inst| {
                    let kept = !i.def().is_some_and(|d| regs.contains(&d));
                    kept && !matches!(i, Inst::Call { .. }) && written(i).is_none_or(|(to, n)| !roots.overlap(addr, f.ty(*dst).size(), to, n))
                };
                let holds = way.iter().all(|&w| {
                    let insts = &f.blocks[w].insts;
                    let (from, to) = (if w == b { k + 1 } else { 0 }, if w == x { n.min(insts.len()) } else { insts.len() });
                    insts[from..to].iter().all(same)
                });
                let user = &f.blocks[x];
                let plain = match user.insts.get(n) {
                    Some(i) => !i.addrs().iter().any(|a| a.regs().contains(dst)) && i.uses().iter().filter(|r| *r == dst).count() == 1,
                    None => user.term.uses().iter().filter(|r| *r == dst).count() == 1,
                };
                // Another index in use around it would make room for this one,
                // and come back.
                let indexes = |i: &Inst| i.addrs().iter().flat_map(|a| a.regs()).filter(|r| !regs.contains(r)).collect::<Vec<_>>();
                let (before, behind) = user.insts.split_at(n.min(user.insts.len()));
                let behind: Vec<VReg> = behind.iter().flat_map(indexes).collect();
                let torn = before.iter().flat_map(indexes).any(|r| behind.contains(&r));
                let there = |r: &VReg| user.insts.iter().skip(n).any(|i| i.uses().contains(r)) || live.behind(&user.term, *r);
                holds && plain && !torn && regs.iter().all(there)
            };
            if rest.iter().all(again) {
                found.extend(rest.iter().map(|&(x, n)| (x, n, *dst, addr.clone())));
            }
        }
    }
    found.sort_by_key(|p| std::cmp::Reverse((p.0, p.1)));
    for (x, n, v, addr) in found {
        let r = f.new_vreg(f.ty(v));
        let new = |o: VReg| Operand::Reg(if o == v { r } else { o });
        let n = n.min(f.blocks[x].insts.len());
        match f.blocks[x].insts.get_mut(n) {
            Some(i) => i.map_uses(&mut { new }),
            None => f.blocks[x].term.map_uses(&mut { new }),
        }
        f.blocks[x].insts.insert(n, Inst::Load { dst: r, addr, volatile: false });
    }
}

/// A 32-bit variable is read where it is, two words at a time, by each that
/// wants it: a copy in direct page costs more to make than it saves. So is one
/// that was just stored.
pub fn longs_in_place(f: &mut Func) {
    let defs = def_counts(f);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let (roots, preds, loops) = (Roots::of(f), f.preds(), find_loops(f));
    let inside = |b: usize| loops.iter().filter(|l| l.body.contains(&b)).count();
    let live = crate::dce::Live::of(f);
    for b in 0..f.blocks.len() {
        let mut k = 0;
        while k < f.blocks[b].insts.len() {
            k += 1;
            let insts = &f.blocks[b].insts;
            let (v, addr, kept) = match &insts[k - 1] {
                Inst::Load { dst, addr, volatile: false } if uses[dst.0 as usize] > 1 => (*dst, addr.clone(), 0),
                // (Made for the store, which then takes it as it comes.)
                Inst::Store { src: Operand::Reg(r), addr, volatile: false, .. } if k > 1 && insts[k - 2].def() == Some(*r) => (*r, addr.clone(), 1),
                _ => continue,
            };
            let near = match addr.base {
                Base::Global(_) => true,
                Base::Reg(p) => f.ty(p) == IrTy::I16,
                _ => false,
            };
            let most = uses[v.0 as usize];
            if f.ty(v) != IrTy::I32 || defs[v.0 as usize] != 1 || most <= kept || most > 7 || !near || addr.index.is_some_and(|(_, s)| s != 1) {
                continue;
            }
            let regs = addr.regs();
            // Its readers from there on, for as long as memory holds the same.
            let mut found: Vec<(usize, usize)> = vec![];
            let mut good = vec![false; f.blocks.len()];
            let mut todo = vec![(b, k)];
            let mut fits = true;
            while let Some((x, from)) = todo.pop() {
                let block = &f.blocks[x];
                let mut holds = true;
                let mut last = None;
                for (n, i) in block.insts.iter().enumerate().skip(from) {
                    let count = i.uses().iter().filter(|r| **r == v).count();
                    if count > 0 {
                        fits &= count == 1
                            && match i {
                                Inst::Bin { op: BinOp::Add | BinOp::Sub | BinOp::And | BinOp::Or | BinOp::Xor, .. } | Inst::Cmp { .. } => true,
                                Inst::AddWord { a, .. } => *a == Operand::Reg(v),
                                Inst::Store { src, .. } => *src == Operand::Reg(v),
                                _ => false,
                            };
                        found.push((x, n));
                        last = Some(n);
                    }
                    let same = !i.def().is_some_and(|d| regs.contains(&d));
                    holds = same && !matches!(i, Inst::Call { .. }) && written(i).is_none_or(|(to, n)| !roots.overlap(&addr, 4, to, n));
                    if !holds {
                        break;
                    }
                }
                if holds {
                    let count = block.term.uses().iter().filter(|r| **r == v).count();
                    if count > 0 {
                        fits &= count == 1 && matches!(block.term, Term::BrCmp { .. });
                        found.push((x, usize::MAX));
                        last = Some(usize::MAX);
                    }
                }
                // The registers of the address are there for others anyway.
                if let Some(n) = last {
                    let later = |r: &VReg| block.insts.iter().skip(n).any(|i| i.uses().contains(r)) || live.behind(&block.term, *r);
                    fits &= regs.iter().all(later) && inside(x) <= inside(b);
                }
                good[x] = holds;
                if holds {
                    for s in block.term.succs() {
                        let s = s.0 as usize;
                        if s != 0 && s != b && !good[s] && preds[s].iter().all(|p| good[p.0 as usize]) && !todo.contains(&(s, 0)) {
                            todo.push((s, 0));
                        }
                    }
                }
            }
            if !fits || found.len() as u32 + kept != most {
                continue;
            }
            // The last ones first, so that the places stay true.
            found.sort_unstable_by(|p, q| q.cmp(p));
            for (x, n) in found {
                let r = f.new_vreg(IrTy::I32);
                let new = |o: VReg| Operand::Reg(if o == v { r } else { o });
                let n = n.min(f.blocks[x].insts.len());
                match f.blocks[x].insts.get_mut(n) {
                    Some(i) => i.map_uses(&mut { new }),
                    None => f.blocks[x].term.map_uses(&mut { new }),
                }
                f.blocks[x].insts.insert(n, Inst::Load { dst: r, addr: addr.clone(), volatile: false });
            }
            if kept == 0 {
                k -= 1;
                f.blocks[b].insts.remove(k);
            }
            return longs_in_place(f);
        }
    }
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

/// `oamSetXY(id, o->x, o->y)`: what a call of a function outside the program
/// (`outside`) is given from memory is loaded right before it, where it can go
/// straight to the stack.
pub fn arguments_last(f: &mut Func, outside: &dyn Fn(&str) -> bool) {
    let stack = |c: &Callee| match c {
        Callee::Direct(n) => outside(n),
        Callee::Indirect(_) => true,
    };
    let given = |i: &Inst| matches!(i, Inst::Call { callee, args, .. } if stack(callee) && args.iter().any(|a| a.reg().is_some()));
    if !f.blocks.iter().any(|b| b.insts.iter().any(given)) {
        return;
    }
    let defs = def_counts(f);
    let mut uses = vec![0u32; f.vregs.len()];
    f.blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.uses()).chain(b.term.uses())).for_each(|r| uses[r.0 as usize] += 1);
    let roots = Roots::of(f);
    for b in &mut f.blocks {
        for call in 0..b.insts.len() {
            let args: Vec<VReg> = match &b.insts[call] {
                i @ Inst::Call { args, .. } if given(i) => args.iter().filter_map(|a| a.reg()).collect(),
                _ => continue,
            };
            let mut before = call;
            for j in (0..call).rev() {
                match &b.insts[j] {
                    Inst::Call { .. } => break,
                    Inst::Load { dst, addr, volatile: false } if args.contains(dst) && defs[dst.0 as usize] == 1 && uses[dst.0 as usize] == 1 => {
                        let (regs, size) = (addr.regs(), f.vregs[dst.0 as usize].size());
                        // (An index just made is in A, for this load.)
                        let made = j > 0 && b.insts[j - 1].def().is_some_and(|d| regs.contains(&d));
                        let changed = |i: &Inst| i.def().is_some_and(|d| regs.contains(&d)) || written(i).is_some_and(|(a, n)| roots.overlap(a, n, addr, size));
                        let volatile = |i: &Inst| matches!(i, Inst::Load { volatile: true, .. } | Inst::Store { volatile: true, .. });
                        if !made && !b.insts[j + 1..before].iter().any(|i| changed(i) || volatile(i)) {
                            b.insts[j..before].rotate_left(1);
                            before -= 1;
                        }
                    }
                    _ => {}
                }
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
    // A load whose operation has its other operand made in between comes after
    // that, to be read in place.
    for b in &mut f.blocks {
        for k in 2..b.insts.len() {
            let Inst::Bin { op, a: Operand::Reg(x), b: Operand::Reg(y), .. } = &b.insts[k] else { continue };
            let (op, x, y) = (*op, *x, *y);
            let Some(made) = b.insts[k - 1].def().filter(|d| x != y && [x, y].contains(d)) else { continue };
            let early = if made == y { x } else { y };
            let word = |r: VReg| f.vregs[r.0 as usize].size() <= 2;
            if !once(&early) || !word(early) || !word(made) || !(op.commutative() || op == BinOp::Sub && early == y) {
                continue;
            }
            let Some(j) = b.insts[..k - 1].iter().rposition(|i| i.def() == Some(early)) else { continue };
            let Inst::Load { addr, volatile: false, .. } = &b.insts[j] else { continue };
            let regs = addr.regs();
            let still = |i: &Inst| !i.has_side_effects() && !i.def().is_some_and(|d| regs.contains(&d));
            let there = regs.iter().all(|r| b.insts[k..].iter().any(|i| i.uses().contains(r)));
            if j + 2 > k || !there || !b.insts[j + 1..k].iter().all(still) || !b.insts[j + 1..k].iter().all(|i| i.def().is_none_or(word)) {
                continue;
            }
            if matches!(b.insts[k - 1], Inst::Load { .. }) {
                if j + 2 < k {
                    b.insts[j..k - 1].rotate_left(1);
                }
            } else {
                b.insts[j..k].rotate_left(1);
                if let Inst::Bin { a, b, .. } = &mut b.insts[k] {
                    (*a, *b) = (Operand::Reg(made), Operand::Reg(early));
                }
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
