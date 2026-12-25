//! Values kept in direct page around the calls they live across.
//!
//! Code outside the program (PVSnesLib) may change all of direct page, so a
//! value that lives across a call of it has its home in the function's frame,
//! for all of its life: also in the loop in which that call hardly ever
//! happens. Here such a value is put away before the call and brought back
//! after it, if that costs less.

use crate::alloc::{Alloc, Home};
use crate::analysis::{frequency, live_after, liveness, Liveness};
use loomcc_ir::*;

/// More values than this are not worth the time.
const MOST: usize = 48;

/// Clocks (CPU cycles) for a word: to read or write it in direct page and in
/// the frame, and to move it from one to the other.
const NEAR: u64 = 4;
const FRAME: u64 = 5;
const MOVE: u64 = NEAR + FRAME;

fn words(t: IrTy) -> u64 {
    t.size().div_ceil(2) as u64
}

/// The registers through which an instruction reaches memory, far pointers
/// apart from indexes.
fn reached(i: &Inst) -> (Vec<VReg>, Vec<VReg>) {
    let (mut far, mut index) = (vec![], vec![]);
    let addrs: Vec<&Addr> = match i {
        Inst::Load { addr, .. } | Inst::Store { addr, .. } => vec![addr],
        Inst::Memcpy { dst, src, .. } => vec![dst, src],
        _ => vec![],
    };
    for a in addrs {
        if let Base::Reg(r) = a.base {
            far.push(r);
        }
        index.extend(a.index.map(|i| i.0));
    }
    (far, index)
}

/// What a function's values cost where they are, by how often each block runs.
pub fn cost(f: &Func, a: &Alloc, weights: &[u32]) -> u64 {
    let mut sum = 0;
    let of = |r: VReg| {
        let n = r.0 as usize;
        if a.forwarded[n] || a.folded[n].is_some() || a.into[n].is_some() {
            return 0;
        }
        words(f.ty(r))
            * match a.homes[n] {
                Home::None => 0,
                Home::X | Home::Y => 2,
                Home::Dp(_) => NEAR,
                _ => FRAME,
            }
    };
    for (b, &w) in f.blocks.iter().zip(weights) {
        let mut here = 0;
        for i in &b.insts {
            let (far, index) = reached(i);
            // (A copy to the same home is none.)
            if let Inst::Mov { dst, src: Operand::Reg(s) } = i {
                if a.homes[dst.0 as usize] == a.homes[s.0 as usize] {
                    continue;
                }
            }
            for r in i.uses().into_iter().chain(i.def()) {
                here += of(r);
            }
            for r in far {
                here += match a.homes[r.0 as usize] {
                    // `lda [dp]`
                    Home::Dp(_) if f.ty(r) != IrTy::I16 => 0,
                    Home::X | Home::Y => 0,
                    _ if a.folded[r.0 as usize].is_some() => 0,
                    _ if f.ty(r) == IrTy::I16 => 1,
                    // To scratch first.
                    _ => 2 * NEAR,
                };
            }
            for r in index {
                here += if matches!(a.homes[r.0 as usize], Home::X | Home::Y) { 0 } else { 1 };
            }
        }
        for r in b.term.uses() {
            here += of(r);
        }
        sum += here * w as u64;
    }
    sum
}

/// For a value: where it is put away and where it is brought back, as places
/// before instructions (the number of instructions: before the block's end).
struct Moves {
    away: Vec<(usize, usize)>,
    back: Vec<(usize, usize)>,
}

fn is_call(i: &Inst) -> bool {
    matches!(i, Inst::Call { .. })
}

/// Before instruction `k`, but not between two of which the first makes what
/// the second takes: that stays in A.
fn earlier(b: &Block, mut k: usize, v: VReg) -> usize {
    // What a call pushes from memory it is given right before it.
    let loads = b.insts[k.min(b.insts.len())..].iter().take_while(|i| matches!(i, Inst::Load { .. })).count();
    if loads > 0 && b.insts.get(k + loads).is_some_and(|c| is_call(c) && b.insts[k].def().is_some_and(|d| c.uses().contains(&d))) {
        k += loads;
    }
    if let Some(call @ Inst::Call { .. }) = b.insts.get(k) {
        let given = |i: &Inst| matches!(i, Inst::Load { dst, .. } if *dst != v && call.uses().contains(dst));
        k = b.insts[..k].iter().rposition(|i| !given(i)).map_or(0, |j| j + 1);
        return k;
    }
    while k > 0 {
        let p = &b.insts[k - 1];
        let Some(d) = p.def() else { break };
        let taken = b.insts.get(k).map_or_else(|| b.term.uses(), |i| i.uses()).contains(&d);
        if !taken || d == v || is_call(p) || p.uses().contains(&v) {
            break;
        }
        k -= 1;
    }
    k
}

fn moves(f: &Func, lv: &Liveness, across: &[Vec<usize>], v: VReg) -> Moves {
    let nb = f.blocks.len();
    let preds = f.preds();
    // Whether the value is in its place in memory only (`gone`), and whether
    // what is in memory is right (`kept`), at the start of each block: where
    // every way there agrees.
    let live = |b: usize| lv.live_in[b].get(v.0);
    let walk = |b: usize, mut gone: bool, mut kept: bool, out: &mut Moves| {
        for (k, i) in f.blocks[b].insts.iter().enumerate() {
            if gone && i.uses().contains(&v) {
                out.back.push((b, earlier(&f.blocks[b], k, v)));
                gone = false;
            }
            if across[b].contains(&k) {
                if !kept && !gone {
                    out.away.push((b, earlier(&f.blocks[b], k, v)));
                }
                (gone, kept) = (true, true);
            }
            if i.def() == Some(v) {
                (gone, kept) = (false, false);
            }
        }
        if gone && f.blocks[b].term.uses().contains(&v) {
            out.back.push((b, earlier(&f.blocks[b], f.blocks[b].insts.len(), v)));
            gone = false;
        }
        (gone, kept)
    };
    let none = || Moves { away: vec![], back: vec![] };
    let mut start = vec![(true, true); nb];
    start[0] = (false, false);
    loop {
        let end: Vec<(bool, bool)> = (0..nb).map(|b| walk(b, start[b].0, start[b].1, &mut none())).collect();
        let mut changed = false;
        for b in 1..nb {
            let now = preds[b].iter().fold((true, true), |s, p| (s.0 && end[p.0 as usize].0, s.1 && end[p.0 as usize].1));
            changed |= now != start[b];
            start[b] = now;
        }
        if !changed {
            break;
        }
    }
    let mut out = none();
    for b in 0..nb {
        let (gone, _) = walk(b, start[b].0, start[b].1, &mut out);
        let wanted = f.blocks[b].term.succs().iter().any(|s| live(s.0 as usize) && !start[s.0 as usize].0);
        if gone && wanted {
            out.back.push((b, earlier(&f.blocks[b], f.blocks[b].insts.len(), v)));
        }
    }
    out
}

/// The function with those of `chosen` put away around calls.
fn rewrite(f: &Func, chosen: &[(VReg, Moves)]) -> Func {
    let mut g = f.clone();
    let mut places: Vec<(usize, usize, Inst)> = vec![];
    for (v, m) in chosen {
        let there = g.new_vreg(f.ty(*v));
        places.extend(m.away.iter().map(|&(b, k)| (b, k, Inst::Mov { dst: there, src: Operand::Reg(*v) })));
        places.extend(m.back.iter().map(|&(b, k)| (b, k, Inst::Mov { dst: *v, src: Operand::Reg(there) })));
    }
    // (What goes to one place keeps its order: back, if at all, then away.)
    places.sort_by_key(|p| (p.0, std::cmp::Reverse(p.1)));
    for (b, k, i) in places {
        g.blocks[b].insts.insert(k, i);
    }
    g
}

/// A better version of the function, if there is one. `allocate`: gives a
/// version its homes.
pub fn put_away(f: &Func, a: &Alloc, allocate: &dyn Fn(&Func) -> Alloc) -> Option<(Func, Alloc)> {
    if !f.blocks.iter().any(|b| b.insts.iter().any(is_call)) {
        return None;
    }
    let weights = frequency(f);
    let lv = liveness(f);
    // The calls that each value lives across.
    let n = f.vregs.len();
    let mut across: Vec<Vec<(usize, usize)>> = vec![vec![]; n];
    for (bi, b) in f.blocks.iter().enumerate() {
        if !b.insts.iter().any(is_call) {
            continue;
        }
        let after = live_after(f, &lv, bi);
        for (k, i) in b.insts.iter().enumerate().filter(|(_, i)| is_call(i)) {
            after[k].iter().filter(|&v| i.def() != Some(VReg(v))).for_each(|v| across[v as usize].push((bi, k)));
        }
    }
    // What each costs in the frame, over what it would in direct page.
    let mut more = vec![0u64; n];
    for (b, &w) in f.blocks.iter().zip(&weights) {
        for i in &b.insts {
            let (far, index) = reached(i);
            for r in i.uses().into_iter().chain(i.def()) {
                more[r.0 as usize] += w as u64 * words(f.ty(r)) * (FRAME - NEAR);
            }
            for r in far {
                more[r.0 as usize] += w as u64 * if f.ty(r) == IrTy::I16 { 3 } else { 4 * NEAR };
            }
            for r in index {
                more[r.0 as usize] += w as u64 * 3;
            }
        }
        for r in b.term.uses() {
            more[r.0 as usize] += w as u64 * words(f.ty(r)) * (FRAME - NEAR);
        }
    }
    let mut chosen: Vec<(u64, VReg, Moves)> = vec![];
    for v in (0..n as u32).map(VReg) {
        let k = v.0 as usize;
        if across[k].is_empty() || !matches!(a.homes[k], Home::Frame(_)) || more[k] == 0 {
            continue;
        }
        let mut at = vec![vec![]; f.blocks.len()];
        across[k].iter().for_each(|&(b, i)| at[b].push(i));
        let m = moves(f, &lv, &at, v);
        let price: u64 = m.away.iter().chain(&m.back).map(|&(b, _)| weights[b] as u64 * words(f.ty(v)) * MOVE).sum();
        if price < more[k] {
            chosen.push((more[k] - price, v, m));
        }
    }
    chosen.sort_by_key(|c| (std::cmp::Reverse(c.0), c.1 .0));
    chosen.truncate(MOST);
    let mut chosen: Vec<(VReg, Moves)> = chosen.into_iter().map(|c| (c.1, c.2)).collect();
    let before = cost(f, a, &weights);
    let mut best: Option<(u64, Func, Alloc)> = None;
    for _ in 0..6 {
        if chosen.is_empty() {
            break;
        }
        let g = rewrite(f, &chosen);
        let b = allocate(&g);
        let now = cost(&g, &b, &weights);
        // Next without those that found no room; failing that, with the
        // better half.
        let all = chosen.len();
        chosen.retain(|(v, _)| !matches!(b.homes[v.0 as usize], Home::Frame(_)));
        let room = chosen.len() == all;
        if now < best.as_ref().map_or(before, |b| b.0) {
            best = Some((now, g, b));
            if room {
                break;
            }
        } else if room {
            chosen.truncate(all / 2);
        }
    }
    best.map(|(_, g, b)| (g, b))
}
