//! One register for each use a program makes of a variable.
//!
//! C code uses one `i` for all the loops of a function. The values it has in
//! one loop have nothing to do with those in the next, so each gets a register
//! of its own (a web: definitions that reach a common use). The other passes
//! can then say things of a register that are true of only one of the loops,
//! and the loops can keep it in different places.

use crate::copy::def_counts;
use loomcc_ir::*;

fn find(up: &mut [usize], mut x: usize) -> usize {
    while up[x] != x {
        up[x] = up[up[x]];
        x = up[x];
    }
    x
}

pub fn split_webs(f: &mut Func) -> bool {
    let counts = def_counts(f);
    // The definitions of the registers that have several, after what each such
    // register holds on entry.
    let many: Vec<usize> = (0..f.vregs.len()).filter(|&r| counts[r] > 1).collect();
    if many.is_empty() {
        return false;
    }
    let mut first = vec![usize::MAX; f.vregs.len()];
    many.iter().enumerate().for_each(|(k, &r)| first[r] = k);
    let mut of: Vec<usize> = many.clone();
    let mut names = std::collections::HashMap::new();
    for (b, block) in f.blocks.iter().enumerate() {
        for (k, i) in block.insts.iter().enumerate() {
            if let Some(d) = i.def().filter(|d| first[d.0 as usize] != usize::MAX) {
                names.insert((b, k), of.len());
                of.push(d.0 as usize);
            }
        }
    }
    let n = of.len();
    let words = n.div_ceil(64);
    let mut same: Vec<Vec<usize>> = vec![vec![]; many.len()];
    of.iter().enumerate().for_each(|(d, &r)| same[first[r]].push(d));
    // Which definitions reach the end of each block.
    let step = |now: &mut [u64], r: usize, d: usize| {
        for &o in &same[first[r]] {
            now[o / 64] &= !(1 << (o % 64));
        }
        now[d / 64] |= 1 << (d % 64);
    };
    let preds = f.preds();
    let start = |b: usize, out: &[Vec<u64>]| {
        let mut now = vec![0u64; words];
        if b == 0 {
            (0..many.len()).for_each(|d| now[d / 64] |= 1 << (d % 64));
        }
        for p in &preds[b] {
            now.iter_mut().zip(&out[p.0 as usize]).for_each(|(a, b)| *a |= b);
        }
        now
    };
    let mut out = vec![vec![0u64; words]; f.blocks.len()];
    loop {
        let mut changed = false;
        for b in 0..f.blocks.len() {
            let mut now = start(b, &out);
            for k in 0..f.blocks[b].insts.len() {
                if let Some(&d) = names.get(&(b, k)) {
                    step(&mut now, of[d], d);
                }
            }
            if now != out[b] {
                out[b] = now;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // Definitions that reach one use belong together.
    let mut up: Vec<usize> = (0..n).collect();
    let mut seen = std::collections::HashMap::new();
    for b in 0..f.blocks.len() {
        let mut now = start(b, &out);
        let mut meet = |u: VReg, k: usize, now: &[u64]| {
            let r = u.0 as usize;
            if first[r] == usize::MAX {
                return;
            }
            let mut here = same[first[r]].iter().copied().filter(|d| now[d / 64] >> (d % 64) & 1 == 1);
            if let Some(a) = here.next() {
                for o in here {
                    let (x, y) = (find(&mut up, a), find(&mut up, o));
                    up[x.max(y)] = x.min(y);
                }
                seen.insert((b, k, u), a);
            }
        };
        for (k, i) in f.blocks[b].insts.iter().enumerate() {
            i.uses().into_iter().for_each(|u| meet(u, k, &now));
            if let Some(&d) = names.get(&(b, k)) {
                step(&mut now, of[d], d);
            }
        }
        f.blocks[b].term.uses().into_iter().for_each(|u| meet(u, usize::MAX, &now));
    }
    // The web of the value on entry, and otherwise the first, keeps the name.
    let mut name: Vec<Option<VReg>> = vec![None; n];
    let mut did = false;
    let used: std::collections::HashSet<usize> = seen.values().map(|&d| find(&mut up, d)).collect();
    let params: Vec<VReg> = f.param_regs.iter().flatten().chain(&f.sret_reg).copied().collect();
    for (k, &r) in many.iter().enumerate() {
        let mut kept = false;
        let r = VReg(r as u32);
        for &d in &same[k] {
            let w = find(&mut up, d);
            if name[w].is_some() || d < many.len() && !params.contains(&r) && !used.contains(&w) {
                continue;
            }
            name[w] = Some(if kept {
                did = true;
                let new = f.new_vreg(f.ty(r));
                f.signed[new.0 as usize] = f.is_signed(r);
                f.places[new.0 as usize] = f.places[r.0 as usize];
                new
            } else {
                r
            });
            kept = true;
        }
    }
    if !did {
        return false;
    }
    for b in 0..f.blocks.len() {
        for k in 0..=f.blocks[b].insts.len() {
            let term = k == f.blocks[b].insts.len();
            let at = if term { usize::MAX } else { k };
            let mut to = |u: VReg| Operand::Reg(seen.get(&(b, at, u)).and_then(|&d| name[find(&mut up, d)]).unwrap_or(u));
            if term {
                f.blocks[b].term.map_uses(&mut to);
            } else {
                f.blocks[b].insts[k].map_uses(&mut to);
                if let Some(&d) = names.get(&(b, k)) {
                    let new = name[find(&mut up, d)].unwrap();
                    crate::copy::set_def(&mut f.blocks[b].insts[k], new);
                }
            }
        }
    }
    true
}
