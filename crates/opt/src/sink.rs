//! Work only where its result is wanted.
//!
//! `struct enemy *e = &enemies[i];` stands at the top of a loop whose passes
//! mostly end at `if (!e->kind) continue;`. What is computed for the rest of
//! the pass moves down to it.

use crate::copy::{def_counts, dominates, dominators};
use crate::licm::find_loops;
use loomcc_ir::*;

fn movable(i: &Inst) -> bool {
    match i {
        Inst::Bin { op, .. } => !matches!(op, BinOp::DivS | BinOp::DivU | BinOp::RemS | BinOp::RemU),
        Inst::Mov { .. } | Inst::Un { .. } | Inst::MulWide { .. } | Inst::Cmp { .. } | Inst::Conv { .. } | Inst::Lea { .. } => true,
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
