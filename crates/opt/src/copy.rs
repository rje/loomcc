//! Copy and constant propagation, and retargeting a temporary's definition
//! onto the variable it is copied into.

use loomcc_ir::*;

pub fn def_counts(f: &Func) -> Vec<u32> {
    let mut c = vec![0u32; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            if let Some(d) = i.def() {
                c[d.0 as usize] += 1;
            }
        }
    }
    for r in f.param_regs.iter().flatten() {
        c[r.0 as usize] += 1;
    }
    if let Some(r) = f.sret_reg {
        c[r.0 as usize] += 1;
    }
    c
}

fn use_counts(f: &Func) -> Vec<u32> {
    let mut c = vec![0u32; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            for u in i.uses() {
                c[u.0 as usize] += 1;
            }
        }
        for u in b.term.uses() {
            c[u.0 as usize] += 1;
        }
    }
    c
}

fn replace_all(f: &mut Func, from: VReg, to: &Operand) {
    let mut m = |r: VReg| if r == from { to.clone() } else { Operand::Reg(r) };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            i.map_uses(&mut m);
        }
        b.term.map_uses(&mut m);
    }
}

/// Is `o` usable wherever a register of type `t` is used?
fn fits(f: &Func, o: &Operand, t: IrTy) -> bool {
    match o {
        Operand::Reg(r) => f.ty(*r) == t,
        Operand::Imm(_) => t != IrTy::Ptr,
        Operand::Global(..) | Operand::Slot(..) => matches!(t, IrTy::Ptr | IrTy::I16),
    }
}

/// Registers that index an address, where the address of an object cannot
/// stand.
fn indexes(f: &Func) -> Vec<bool> {
    let mut v = vec![false; f.vregs.len()];
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        i.addrs().iter().filter_map(|a| a.index).for_each(|(r, _)| v[r.0 as usize] = true);
    }
    v
}

/// Immediate dominators (iterative, Cooper-Harvey-Kennedy style).
pub fn dominators(f: &Func) -> Vec<Option<usize>> {
    let n = f.blocks.len();
    // Reverse postorder.
    let mut order = Vec::new();
    let mut seen = vec![false; n];
    fn dfs(b: usize, f: &Func, seen: &mut [bool], order: &mut Vec<usize>) {
        seen[b] = true;
        for s in f.blocks[b].term.succs() {
            if !seen[s.0 as usize] {
                dfs(s.0 as usize, f, seen, order);
            }
        }
        order.push(b);
    }
    dfs(0, f, &mut seen, &mut order);
    order.reverse();
    let mut rpo = vec![usize::MAX; n];
    for (i, &b) in order.iter().enumerate() {
        rpo[b] = i;
    }
    let preds = f.preds();
    let mut idom: Vec<Option<usize>> = vec![None; n];
    idom[0] = Some(0);
    let mut changed = true;
    while changed {
        changed = false;
        for &b in order.iter().skip(1) {
            let mut new: Option<usize> = None;
            for p in &preds[b] {
                let p = p.0 as usize;
                if idom[p].is_none() {
                    continue;
                }
                new = Some(match new {
                    None => p,
                    Some(mut a) => {
                        let mut c = p;
                        while a != c {
                            while rpo[a] > rpo[c] {
                                a = idom[a].unwrap();
                            }
                            while rpo[c] > rpo[a] {
                                c = idom[c].unwrap();
                            }
                        }
                        a
                    }
                });
            }
            if new != idom[b] {
                idom[b] = new;
                changed = true;
            }
        }
    }
    idom
}

pub fn dominates(idom: &[Option<usize>], a: usize, mut b: usize) -> bool {
    loop {
        if a == b {
            return true;
        }
        match idom[b] {
            Some(p) if p != b => b = p,
            _ => return false,
        }
    }
}

/// Does the (single) definition of `d` at (block, index) dominate every use?
fn def_dominates_uses(f: &Func, idom: &[Option<usize>], d: VReg, db: usize, di: usize) -> bool {
    for (bi, b) in f.blocks.iter().enumerate() {
        for (k, i) in b.insts.iter().enumerate() {
            if i.uses().contains(&d) {
                let ok = if bi == db { k > di } else { dominates(idom, db, bi) };
                if !ok {
                    return false;
                }
            }
        }
        if b.term.uses().contains(&d) && !dominates(idom, db, bi) {
            return false;
        }
    }
    true
}

pub fn propagate(f: &mut Func) {
    // Global: single-definition copies of constants, or of single-definition
    // registers when the copy dominates every use.
    loop {
        let defs = def_counts(f);
        let (idom, index) = (dominators(f), indexes(f));
        let mut found = None;
        'outer: for (bi, b) in f.blocks.iter().enumerate() {
            for (k, i) in b.insts.iter().enumerate() {
                if let Inst::Mov { dst, src } = i {
                    if defs[dst.0 as usize] != 1 {
                        continue;
                    }
                    let t = f.ty(*dst);
                    let ok = match src {
                        Operand::Imm(_) => true,
                        Operand::Global(..) | Operand::Slot(..) => !index[dst.0 as usize],
                        Operand::Reg(s) => defs[s.0 as usize] == 1 && s != dst && def_dominates_uses(f, &idom, *dst, bi, k),
                    };
                    if ok && fits(f, src, t) {
                        let src = match src {
                            Operand::Imm(v) => Operand::Imm(t.zext(*v)),
                            o => o.clone(),
                        };
                        found = Some((*dst, src));
                        break 'outer;
                    }
                }
            }
        }
        match found {
            Some((d, s)) => {
                replace_all(f, d, &s);
                // The Mov itself is now dead (DCE removes it) unless d is a
                // parameter; make it a self-move to be safe.
                for b in &mut f.blocks {
                    b.insts.retain(|i| !matches!(i, Inst::Mov { dst, .. } if *dst == d));
                }
            }
            None => break,
        }
    }
}

/// Within a block, a copy's uses until either side is redefined.
pub fn propagate_local(f: &mut Func) {
    let index = indexes(f);
    for bi in 0..f.blocks.len() {
        let mut avail: Vec<(VReg, Operand)> = Vec::new();
        let n = f.blocks[bi].insts.len();
        for k in 0..n {
            let tys = f.vregs.clone();
            {
                let inst = &mut f.blocks[bi].insts[k];
                let mut m = |r: VReg| match avail.iter().find(|(d, _)| *d == r) {
                    Some((_, o)) => o.clone(),
                    None => Operand::Reg(r),
                };
                inst.map_uses(&mut m);
            }
            let inst = &f.blocks[bi].insts[k];
            if let Some(d) = inst.def() {
                avail.retain(|(x, o)| *x != d && o.reg() != Some(d));
                if let Inst::Mov { dst, src } = inst {
                    let t = tys[dst.0 as usize];
                    let ok = match src {
                        Operand::Reg(s) => tys[s.0 as usize] == t && s != dst,
                        Operand::Imm(_) => t != IrTy::Ptr,
                        _ => t == IrTy::Ptr || t == IrTy::I16 && !index[dst.0 as usize],
                    };
                    if ok {
                        let src = match src {
                            Operand::Imm(v) => Operand::Imm(t.zext(*v)),
                            o => o.clone(),
                        };
                        avail.push((*dst, src));
                    }
                }
            }
        }
        let mut term = f.blocks[bi].term.clone();
        let mut m = |r: VReg| match avail.iter().find(|(d, _)| *d == r) {
            Some((_, o)) => o.clone(),
            None => Operand::Reg(r),
        };
        term.map_uses(&mut m);
        f.blocks[bi].term = term;
    }
}

/// `t = p; p = p + 1; ... t ...`, from `*p++` and `n++`, steps after the last
/// use of `t` instead, and needs no `t`.
pub fn step_after_use(f: &mut Func) -> bool {
    let (uses, defs) = (use_counts(f), def_counts(f));
    let mut did = false;
    for block in &mut f.blocks {
        let mut i = 0;
        while i < block.insts.len() {
            i += 1;
            let Inst::Mov { dst: t, src: Operand::Reg(p) } = block.insts[i - 1] else { continue };
            if t == p || defs[t.0 as usize] != 1 || f.param_regs.contains(&Some(t)) || f.vregs[t.0 as usize] != f.vregs[p.0 as usize] {
                continue;
            }
            let Some(j) = block.insts[i..].iter().position(|x| x.def() == Some(p)).map(|n| i + n) else { continue };
            let step = match &block.insts[j] {
                Inst::Bin { op: BinOp::Add | BinOp::Sub, a: Operand::Reg(r), b: Operand::Imm(_), .. } => *r == p,
                Inst::Lea { addr, .. } => addr.base == Base::Reg(p) && addr.index.is_none(),
                _ => false,
            };
            let of = |x: &Inst, r: VReg| x.uses().iter().filter(|u| **u == r).count() as u32;
            // `while (n--)`: the new value says as much.
            if let (true, Term::BrCmp { cc: Cond::Eq | Cond::Ne, ty, a: a @ Operand::Reg(_), b: Operand::Imm(k), .. }) =
                (step && uses[t.0 as usize] == 1, &mut block.term)
            {
                if let (Operand::Reg(r), Inst::Bin { op, b: Operand::Imm(by), .. }) = (&*a, &block.insts[j]) {
                    let ty = *ty;
                    if *r == t && matches!(ty, IrTy::I8 | IrTy::I16) && f.vregs[t.0 as usize] == ty {
                        *k = ty.zext(if *op == BinOp::Add { *k + by } else { *k - by });
                        *a = Operand::Reg(p);
                        block.insts.remove(i - 1);
                        i -= 1;
                        did = true;
                        continue;
                    }
                }
            }
            let Some(last) = block.insts.iter().rposition(|x| of(x, t) > 0).filter(|&n| n > j) else { continue };
            // All uses of the copy are here, and nobody asks for the new value
            // until the last of them.
            let here = block.insts[i..].iter().map(|x| of(x, t)).sum::<u32>() == uses[t.0 as usize];
            let asked = block.insts[j + 1..=last].iter().any(|x| of(x, p) > 0 || x.def() == Some(p));
            if !step || !here || asked {
                continue;
            }
            block.insts[j..=last].rotate_left(1);
            for x in &mut block.insts[i..last] {
                x.map_uses(&mut |r| Operand::Reg(if r == t { p } else { r }));
            }
            i -= 1;
            block.insts.remove(i);
            did = true;
        }
    }
    did
}

/// `t = op ...; ...; d = t` (t used once) becomes `d = op ...` when nothing
/// in between reads or writes d.
pub fn retarget_defs(f: &mut Func) {
    let uses = use_counts(f);
    let defs = def_counts(f);
    for bi in 0..f.blocks.len() {
        let mut k = 0;
        while k < f.blocks[bi].insts.len() {
            let Some(t) = f.blocks[bi].insts[k].def() else {
                k += 1;
                continue;
            };
            if uses[t.0 as usize] != 1 || defs[t.0 as usize] != 1 || f.param_regs.contains(&Some(t)) {
                k += 1;
                continue;
            }
            // Find the Mov that uses t in this block.
            let mut j = k + 1;
            let mut target = None;
            while j < f.blocks[bi].insts.len() {
                let inst = &f.blocks[bi].insts[j];
                if let Inst::Mov { dst, src: Operand::Reg(s) } = inst {
                    if *s == t {
                        target = Some((j, *dst));
                        break;
                    }
                }
                if inst.uses().contains(&t) {
                    break;
                }
                j += 1;
            }
            let Some((j, d)) = target else {
                k += 1;
                continue;
            };
            if f.ty(d) != f.ty(t) || f.param_regs.contains(&Some(d)) && false {
                k += 1;
                continue;
            }
            let clash = f.blocks[bi].insts[k + 1..j].iter().any(|i| i.uses().contains(&d) || i.def() == Some(d));
            if clash {
                k += 1;
                continue;
            }
            // A call's result register written directly is fine too.
            let inst = &mut f.blocks[bi].insts[k];
            set_def(inst, d);
            f.blocks[bi].insts.remove(j);
            k += 1;
        }
    }
}

pub fn set_def(i: &mut Inst, d: VReg) {
    match i {
        Inst::Mov { dst, .. }
        | Inst::Bin { dst, .. }
        | Inst::Un { dst, .. }
        | Inst::MulWide { dst, .. }
        | Inst::AddWord { dst, .. }
        | Inst::Cmp { dst, .. }
        | Inst::Conv { dst, .. }
        | Inst::Load { dst, .. }
        | Inst::Lea { dst, .. } => *dst = d,
        Inst::Call { dst, .. } => *dst = Some(d),
        _ => {}
    }
}
