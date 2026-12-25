//! CFG clean-up: constant branches, jump threading, block merging,
//! unreachable-block removal (with renumbering; block 0 stays the entry).

use loomcc_ir::*;

pub fn simplify(f: &mut Func) {
    loop {
        let mut changed = false;
        changed |= fold_branches(f);
        changed |= thread_jumps(f);
        changed |= thread_known(f);
        changed |= merge_blocks(f);
        changed |= remove_unreachable(f);
        if !changed {
            break;
        }
    }
}

fn fold_branches(f: &mut Func) -> bool {
    let mut changed = false;
    for b in &mut f.blocks {
        let new = match &b.term {
            Term::Br { cond: Operand::Imm(v), t, f: fb } => Some(Term::Jmp(if *v != 0 { *t } else { *fb })),
            Term::Br { cond: Operand::Global(..) | Operand::Slot(..), t, .. } => Some(Term::Jmp(*t)),
            Term::BrCmp { cc, ty, a: Operand::Imm(x), b: Operand::Imm(y), t, f: fb } => Some(Term::Jmp(if cc.eval(*ty, *x, *y) { *t } else { *fb })),
            Term::BrCmp { t, f: fb, .. } if t == fb => Some(Term::Jmp(*t)),
            Term::Br { t, f: fb, .. } if t == fb => Some(Term::Jmp(*t)),
            Term::Switch { val: Operand::Imm(v), ty, cases, default } => {
                let x = ty.zext(*v);
                Some(Term::Jmp(cases.iter().find(|c| ty.zext(c.0) == x).map(|c| c.1).unwrap_or(*default)))
            }
            Term::Switch { cases, default, .. } if cases.iter().all(|c| c.1 == *default) => Some(Term::Jmp(*default)),
            _ => None,
        };
        if let Some(t) = new {
            b.term = t;
            changed = true;
        }
    }
    changed
}

/// Where a jump to `b` really goes (through empty blocks that only jump).
fn final_target(f: &Func, mut b: BlockId) -> BlockId {
    let mut steps = 0;
    while steps < 64 {
        let blk = &f.blocks[b.0 as usize];
        match blk.term {
            Term::Jmp(n) if blk.insts.is_empty() && n != b => b = n,
            _ => break,
        }
        steps += 1;
    }
    b
}

/// Would a copy of `t` at the end of block `i` jump into the middle of a loop
/// that starts with `t`? Such a loop is none for the other passes.
fn second_entry(f: &Func, i: usize, t: BlockId) -> bool {
    let t = t.0 as usize;
    let succs = f.blocks[t].term.succs();
    // (Most have no way back.)
    if succs.len() < 2 || !f.blocks.iter().any(|b| b.term.succs().iter().any(|s| s.0 as usize == t)) {
        return false;
    }
    crate::licm::find_loops(f).iter().any(|l| l.header == t && !l.body.contains(&i) && succs.iter().all(|s| l.body.contains(&(s.0 as usize))))
}

fn thread_jumps(f: &mut Func) -> bool {
    let mut changed = false;
    for i in 0..f.blocks.len() {
        let succs: Vec<BlockId> = f.blocks[i].term.succs();
        let targets: Vec<BlockId> = succs.iter().map(|&s| final_target(f, s)).collect();
        if succs != targets {
            for (s, &t) in f.blocks[i].term.succs_mut().into_iter().zip(&targets) {
                *s = t;
            }
            changed = true;
        }
        // An empty block ending in a return or branch can be copied into a
        // predecessor that jumps to it (tail duplication of tiny blocks).
        if let Term::Jmp(t) = f.blocks[i].term {
            let tb = &f.blocks[t.0 as usize];
            if tb.insts.is_empty() && t.0 as usize != i && !second_entry(f, i, t) {
                if let Term::Ret(_) | Term::BrCmp { .. } | Term::Br { .. } = tb.term {
                    let nt = tb.term.clone();
                    let place = f.blocks[t.0 as usize].place;
                    f.blocks[i].term = nt;
                    f.blocks[i].place = place;
                    changed = true;
                }
            }
        }
    }
    changed
}

/// `r = 3; goto check; ... check: if (r != 0)`: the block that sets `r` knows
/// where the check goes, and jumps there. An inlined function that returns a
/// status ends like this at each `return`.
fn thread_known(f: &mut Func) -> bool {
    let mut changed = false;
    let mut readers: Option<Vec<Vec<usize>>> = None;
    for i in 0..f.blocks.len() {
        let Term::Jmp(t) = f.blocks[i].term else { continue };
        let to = &f.blocks[t.0 as usize];
        if t.0 as usize == i || to.insts.len() > 3 || !matches!(to.term, Term::BrCmp { .. } | Term::Br { .. }) {
            continue;
        }
        // What the block leaves in a register.
        let left = |r: VReg| match f.blocks[i].insts.iter().rev().find(|x| x.def() == Some(r)) {
            Some(Inst::Mov { src: Operand::Imm(v), .. }) => Some(*v),
            _ => None,
        };
        let mut made: Vec<(VReg, i64)> = vec![];
        let value = |o: &Operand, made: &[(VReg, i64)]| match o {
            Operand::Imm(v) => Some(*v),
            Operand::Reg(r) => made.iter().find(|m| m.0 == *r).map(|m| m.1).or_else(|| left(*r)),
            _ => None,
        };
        for x in &to.insts {
            let v = match x {
                Inst::Conv { kind: kind @ (ConvKind::Zext | ConvKind::Sext | ConvKind::Trunc), dst, src, from } if f.ty(*dst) != IrTy::Ptr => {
                    value(src, &made).map(|v| f.ty(*dst).zext(if *kind == ConvKind::Sext { from.sext(v) } else { from.zext(v) }))
                }
                Inst::Mov { src, .. } => value(src, &made),
                Inst::Cmp { cc, ty, a, b, .. } => match (value(a, &made), value(b, &made)) {
                    (Some(a), Some(b)) => Some(cc.eval(*ty, a, b) as i64),
                    _ => None,
                },
                Inst::Bin { op: BinOp::And, a, b, .. } => match (value(a, &made), value(b, &made)) {
                    (Some(a), Some(b)) => Some(a & b),
                    _ => None,
                },
                _ => None,
            };
            let (Some(v), Some(d)) = (v, x.def()) else { break };
            made.push((d, v));
        }
        if made.len() != to.insts.len() {
            continue;
        }
        let next = match &to.term {
            Term::BrCmp { cc, ty, a, b, t, f: e } => match (value(a, &made), value(b, &made)) {
                (Some(a), Some(b)) => Some(if cc.eval(*ty, a, b) { *t } else { *e }),
                _ => None,
            },
            Term::Br { cond, t, f: e } => value(cond, &made).map(|v| if v != 0 { *t } else { *e }),
            _ => None,
        };
        let Some(next) = next.filter(|n| *n != t) else { continue };
        // Nobody else may want what the block computes.
        let readers = readers.get_or_insert_with(|| {
            let mut at = vec![vec![]; f.vregs.len()];
            for (b, block) in f.blocks.iter().enumerate() {
                block.insts.iter().flat_map(|x| x.uses()).chain(block.term.uses()).for_each(|r| at[r.0 as usize].push(b));
            }
            at
        });
        if made.iter().any(|(r, _)| readers[r.0 as usize].iter().any(|b| *b != t.0 as usize)) {
            continue;
        }
        f.blocks[i].term = Term::Jmp(next);
        changed = true;
    }
    changed
}

fn merge_blocks(f: &mut Func) -> bool {
    // A merge moves edges but does not change how many a block has.
    let preds = f.preds();
    let mut changed = false;
    for i in 0..f.blocks.len() {
        while let Term::Jmp(t) = f.blocks[i].term {
            let t = t.0 as usize;
            if t == i || t == 0 || preds[t].len() != 1 || f.blocks[t].insts.is_empty() {
                break;
            }
            let moved = std::mem::replace(&mut f.blocks[t], Block { insts: vec![], term: Term::Unreachable, place: Place::default() });
            f.blocks[i].insts.extend(moved.insts);
            f.blocks[i].term = moved.term;
            f.blocks[i].place = moved.place;
            changed = true;
        }
    }
    changed
}

pub fn remove_unreachable(f: &mut Func) -> bool {
    let n = f.blocks.len();
    let mut seen = vec![false; n];
    let mut stack = vec![0usize];
    while let Some(b) = stack.pop() {
        if seen[b] {
            continue;
        }
        seen[b] = true;
        for s in f.blocks[b].term.succs() {
            stack.push(s.0 as usize);
        }
    }
    if seen.iter().all(|&s| s) {
        return false;
    }
    let mut map = vec![u32::MAX; n];
    let mut blocks = Vec::new();
    for (i, b) in f.blocks.iter().enumerate() {
        if seen[i] {
            map[i] = blocks.len() as u32;
            blocks.push(b.clone());
        }
    }
    for b in &mut blocks {
        for s in b.term.succs_mut() {
            *s = BlockId(map[s.0 as usize]);
        }
    }
    f.blocks = blocks;
    true
}
