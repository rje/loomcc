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

/// Drops what is computed for nobody: into a register that is written again
/// before it is read, or that is read only to compute others of the kind, as
/// a counter that only counts.
pub fn unseen(f: &mut Func) -> bool {
    let words = f.vregs.len().div_ceil(64);
    let has = |s: &[u64], r: VReg| s[r.0 as usize / 64] >> (r.0 % 64) & 1 != 0;
    // Live at the start of each block: at first nothing is.
    let mut starts = vec![vec![0u64; words]; f.blocks.len()];
    let at_end = |starts: &[Vec<u64>], term: &Term| {
        let mut live = vec![0u64; words];
        for s in term.succs() {
            live.iter_mut().zip(&starts[s.0 as usize]).for_each(|(a, b)| *a |= b);
        }
        term.uses().iter().for_each(|r| live[r.0 as usize / 64] |= 1 << (r.0 % 64));
        live
    };
    // Goes up over an instruction; is it of use?
    let up = |live: &mut [u64], i: &Inst| {
        let seen = i.has_side_effects() || i.def().is_none_or(|d| has(live, d));
        if seen {
            i.def().iter().for_each(|d| live[d.0 as usize / 64] &= !(1 << (d.0 % 64)));
            i.uses().iter().for_each(|r| live[r.0 as usize / 64] |= 1 << (r.0 % 64));
        }
        seen
    };
    loop {
        let mut changed = false;
        for b in (0..f.blocks.len()).rev() {
            let mut live = at_end(&starts, &f.blocks[b].term);
            f.blocks[b].insts.iter().rev().for_each(|i| {
                up(&mut live, i);
            });
            changed |= starts[b] != live;
            starts[b] = live;
        }
        if !changed {
            break;
        }
    }
    let mut did = false;
    for b in &mut f.blocks {
        let mut live = at_end(&starts, &b.term);
        let keep: Vec<bool> = b.insts.iter().rev().map(|i| up(&mut live, i)).collect();
        did |= keep.contains(&false);
        let mut keep = keep.into_iter().rev();
        b.insts.retain(|_| keep.next().unwrap());
    }
    did
}
