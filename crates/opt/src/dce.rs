//! Dead code elimination.

use loomcc_ir::*;

pub fn dce(f: &mut Func) {
    loop {
        let mut uses = vec![0u32; f.vregs.len()];
        for b in &f.blocks {
            for i in &b.insts {
                for u in i.uses() {
                    uses[u.0 as usize] += 1;
                }
            }
            for u in b.term.uses() {
                uses[u.0 as usize] += 1;
            }
        }
        let mut changed = false;
        for b in &mut f.blocks {
            let before = b.insts.len();
            b.insts.retain(|i| {
                if i.has_side_effects() {
                    return true;
                }
                match i.def() {
                    Some(d) => uses[d.0 as usize] > 0,
                    None => true,
                }
            });
            // Self-moves.
            b.insts.retain(|i| !matches!(i, Inst::Mov { dst, src: Operand::Reg(s) } if dst == s));
            changed |= b.insts.len() != before;
        }
        if !changed {
            break;
        }
    }
}

fn has(live: &[u64], r: VReg) -> bool {
    live[r.0 as usize / 64] >> (r.0 % 64) & 1 != 0
}

fn add(live: &mut [u64], r: VReg) {
    live[r.0 as usize / 64] |= 1 << (r.0 % 64);
}

/// The registers that are of use at the start of each block: something reads
/// them that has an effect or is of use itself.
pub struct Live {
    starts: Vec<Vec<u64>>,
}

impl Live {
    pub fn of(f: &Func) -> Live {
        // At first nothing is.
        let mut live = Live { starts: vec![vec![0u64; f.vregs.len().div_ceil(64)]; f.blocks.len()] };
        loop {
            let mut changed = false;
            for b in (0..f.blocks.len()).rev() {
                let mut now = live.at_branch(&f.blocks[b].term);
                f.blocks[b].insts.iter().rev().for_each(|i| {
                    over(&mut now, i);
                });
                changed |= live.starts[b] != now;
                live.starts[b] = now;
            }
            if !changed {
                return live;
            }
        }
    }

    fn at_branch(&self, term: &Term) -> Vec<u64> {
        let mut live = vec![0u64; self.starts[0].len()];
        for s in term.succs() {
            live.iter_mut().zip(&self.starts[s.0 as usize]).for_each(|(a, b)| *a |= b);
        }
        term.uses().iter().for_each(|r| add(&mut live, *r));
        live
    }

    /// Is it of use at the start of this block?
    pub fn at(&self, b: BlockId, r: VReg) -> bool {
        has(&self.starts[b.0 as usize], r)
    }

    /// Is it of use behind this branch?
    pub fn behind(&self, term: &Term, r: VReg) -> bool {
        term.succs().iter().any(|s| has(&self.starts[s.0 as usize], r))
    }
}

/// Goes up over an instruction. Is it of use?
fn over(live: &mut [u64], i: &Inst) -> bool {
    let seen = i.has_side_effects() || i.def().is_none_or(|d| has(live, d));
    if seen {
        i.def().iter().for_each(|d| live[d.0 as usize / 64] &= !(1 << (d.0 % 64)));
        i.uses().iter().for_each(|r| add(live, *r));
    }
    seen
}

/// Drops what is computed for nobody: into a register that is written again
/// before it is read, or that is read only to compute others of the kind, as
/// a counter that only counts.
pub fn unseen(f: &mut Func) -> bool {
    let at = Live::of(f);
    let mut did = false;
    for b in &mut f.blocks {
        let mut live = at.at_branch(&b.term);
        let keep: Vec<bool> = b.insts.iter().rev().map(|i| over(&mut live, i)).collect();
        did |= keep.contains(&false);
        let mut keep = keep.into_iter().rev();
        b.insts.retain(|_| keep.next().unwrap());
    }
    did
}
