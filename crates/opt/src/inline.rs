//! Inlining (whole program: callees from any unit) and dead-function
//! removal.

use loomcc_ir::*;
use std::collections::{HashMap, HashSet};

/// Always inline callees at most this many IR instructions long: about what
/// the call and its arguments take. In a short loop the time is worth more
/// (a long one is often a game's main loop, which waits for the next frame),
/// above all where there is one call in it.
const SMALL: usize = 10;
const SMALL_IN_LOOP: usize = 16;
const ONCE_IN_LOOP: usize = 60;
/// And with -Os.
const NO_LARGER: usize = 6;
const SHORT_LOOP: usize = 60;
/// A function with a single call site in the program (and no other use) is
/// inlined up to this size.
const SINGLE_CALL: usize = 400;
/// Stop growing a caller past this many instructions.
const CALLER_LIMIT: usize = 2000;
/// A small callee's own small callees are inlined with it, this many levels
/// deep and while the caller has grown by less than this. Without limits
/// every function of a long call chain gets a copy of all that is below it.
const MAX_DEPTH: u32 = 4;
const NESTED_GROWTH: usize = 200;

fn size(f: &Func) -> usize {
    f.blocks.iter().map(|b| b.insts.len() + 1).sum()
}

fn call_sites(m: &Module) -> HashMap<String, usize> {
    let mut c = HashMap::new();
    for f in &m.funcs {
        for b in &f.blocks {
            for i in &b.insts {
                if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                    *c.entry(n.clone()).or_insert(0) += 1;
                }
            }
        }
    }
    c
}

/// Functions on a call-graph cycle (never inlined).
fn recursive(m: &Module) -> HashSet<String> {
    let names: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let succ: Vec<Vec<usize>> = m
        .funcs
        .iter()
        .map(|f| {
            let mut v = Vec::new();
            for b in &f.blocks {
                for i in &b.insts {
                    if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                        if let Some(&j) = names.get(n.as_str()) {
                            v.push(j);
                        }
                    }
                }
            }
            v
        })
        .collect();
    let mut rec = HashSet::new();
    for start in 0..m.funcs.len() {
        // Can start reach itself?
        let mut seen = vec![false; m.funcs.len()];
        let mut stack = succ[start].clone();
        while let Some(v) = stack.pop() {
            if v == start {
                rec.insert(m.funcs[start].name.clone());
                break;
            }
            if !seen[v] {
                seen[v] = true;
                stack.extend(succ[v].iter().copied());
            }
        }
    }
    rec
}

pub fn inline_module(m: &mut Module, no_inline_into: &std::collections::HashSet<String>, for_size: bool) {
    let rec = recursive(m);
    for _round in 0..4 {
        let sites = call_sites(m);
        let snapshot: HashMap<String, Func> = m.funcs.iter().map(|f| (f.name.clone(), f.clone())).collect();
        let mut changed = false;
        for fi in 0..m.funcs.len() {
            let caller_name = m.funcs[fi].name.clone();
            if no_inline_into.contains(&caller_name) {
                continue;
            }
            // How many inlined calls each block is inside of.
            let mut depth = vec![0; m.funcs[fi].blocks.len()];
            let short_loops = short_loops(&m.funcs[fi]);
            let mut in_loop = short_loops.0;
            let nested_limit = size(&m.funcs[fi]) + NESTED_GROWTH;
            loop {
                let f = &m.funcs[fi];
                let caller_size = size(f);
                if caller_size > CALLER_LIMIT {
                    break;
                }
                // Find a call to inline.
                let mut pick = None;
                'find: for (bi, b) in f.blocks.iter().enumerate() {
                    for (k, i) in b.insts.iter().enumerate() {
                        if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                            if *n == caller_name || rec.contains(n) {
                                continue;
                            }
                            let Some(g) = snapshot.get(n) else { continue };
                            if g.variadic || g.interrupt != f.interrupt && g.interrupt {
                                continue;
                            }
                            let single = sites.get(n).copied().unwrap_or(0) == 1 && !g.exported && !g.address_taken;
                            let sz = size(g);
                            let nested = depth[bi] == 0 || depth[bi] < MAX_DEPTH && caller_size < nested_limit;
                            let small = match in_loop[bi] {
                                _ if for_size => NO_LARGER,
                                None => SMALL,
                                Some(l) if sz * short_loops.1.get(&(l, n.clone())).unwrap_or(&1) <= ONCE_IN_LOOP => ONCE_IN_LOOP,
                                Some(_) => SMALL_IN_LOOP,
                            };
                            if (sz <= small && nested) || (single && sz <= SINGLE_CALL) {
                                pick = Some((bi, k, g.clone()));
                                break 'find;
                            }
                        }
                    }
                }
                let Some((bi, k, g)) = pick else { break };
                inline_call(&mut m.funcs[fi], bi, k, &g);
                // First the rest of the caller's block, then the callee's.
                depth.push(depth[bi]);
                depth.resize(m.funcs[fi].blocks.len(), depth[bi] + 1);
                in_loop.resize(m.funcs[fi].blocks.len(), in_loop[bi]);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// The innermost loop of each block that is in a short one, and how often each
/// function is called in each.
fn short_loops(f: &Func) -> (Vec<Option<usize>>, HashMap<(usize, String), usize>) {
    let size = |l: &crate::licm::Loop| l.body.iter().map(|&b| f.blocks[b].insts.len()).sum::<usize>();
    let mut loops: Vec<_> = crate::licm::find_loops(f).into_iter().filter(|l| size(l) <= SHORT_LOOP).collect();
    loops.sort_by_key(|l| std::cmp::Reverse(l.body.len()));
    let mut inside = vec![None; f.blocks.len()];
    for (k, l) in loops.iter().enumerate() {
        l.body.iter().for_each(|&b| inside[b] = Some(k));
    }
    let mut calls = HashMap::new();
    for (l, b) in inside.iter().zip(&f.blocks).filter_map(|(l, b)| Some(((*l)?, b))) {
        for i in &b.insts {
            if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                *calls.entry((l, n.clone())).or_insert(0) += 1;
            }
        }
    }
    (inside, calls)
}

/// Replaces the call at `f.blocks[bi].insts[k]` with a copy of `g`.
pub fn inline_call(f: &mut Func, bi: usize, k: usize, g: &Func) {
    let call = f.blocks[bi].insts[k].clone();
    let Inst::Call { dst, args, sret, place: call_place, .. } = call else { return };
    // (Functions of loomcc's own have no lines: that of the call.)
    let from = |p: Place| p.or(call_place);
    // Registers, slots and blocks of the copy.
    let rbase = f.vregs.len() as u32;
    for (i, t) in g.vregs.iter().enumerate() {
        f.vregs.push(*t);
        f.signed.push(g.signed.get(i).copied().unwrap_or(false));
        f.places.push(from(g.places.get(i).copied().unwrap_or_default()));
    }
    let sbase = f.slots.len() as u32;
    for s in &g.slots {
        f.slots.push(Slot { size: s.size, align: s.align, name: format!("{}.{}", g.name, s.name) });
    }
    let r = |v: VReg| VReg(v.0 + rbase);
    let sl = |s: SlotId| SlotId(s.0 + sbase);
    // Split the caller block.
    let tail: Vec<Inst> = f.blocks[bi].insts.split_off(k + 1);
    f.blocks[bi].insts.pop(); // the call
    let cont_place = std::mem::replace(&mut f.blocks[bi].place, call_place);
    let cont_term = std::mem::replace(&mut f.blocks[bi].term, Term::Unreachable);
    let cont = BlockId(f.blocks.len() as u32);
    f.blocks.push(Block { insts: tail, term: cont_term, place: cont_place });
    let bbase = f.blocks.len() as u32;
    // Parameter passing.
    let mut pre = Vec::new();
    for (i, p) in g.params.iter().enumerate() {
        let Some(a) = args.get(i) else { break };
        match p {
            ParamKind::Scalar(_) => {
                if let Some(pr) = g.param_regs[i] {
                    pre.push(Inst::Mov { dst: r(pr), src: a.clone() });
                }
            }
            ParamKind::Aggregate(n) => {
                if let Some(ps) = g.param_slots[i] {
                    let src = match a {
                        Operand::Reg(x) => Addr { base: Base::Reg(*x), offset: 0, index: None, place: Place::default() },
                        Operand::Global(gl, o) => Addr { base: Base::Global(gl.clone()), offset: *o, index: None, place: Place::default() },
                        Operand::Slot(s, o) => Addr { base: Base::Slot(*s), offset: *o, index: None, place: Place::default() },
                        Operand::Imm(v) => Addr { base: Base::Abs(*v as u32), offset: 0, index: None, place: Place::default() },
                    };
                    pre.push(Inst::Memcpy { dst: Addr { base: Base::Slot(sl(ps)), offset: 0, index: None, place: Place::default() }, src, size: *n });
                }
            }
        }
    }
    if let (Some(sr), Some(sa)) = (g.sret_reg, sret) {
        pre.push(Inst::Lea { dst: r(sr), addr: sa });
    }
    f.blocks[bi].insts.extend(pre);
    f.blocks[bi].term = Term::Jmp(BlockId(bbase));
    // Copy the body.
    let map_addr = |a: &Addr| -> Addr {
        Addr {
            base: match &a.base {
                Base::Reg(x) => Base::Reg(r(*x)),
                Base::Slot(s) => Base::Slot(sl(*s)),
                o => o.clone(),
            },
            offset: a.offset,
            index: a.index.map(|(x, s)| (r(x), s)),
            place: from(a.place),
        }
    };
    let map_op = |o: &Operand| -> Operand {
        match o {
            Operand::Reg(x) => Operand::Reg(r(*x)),
            Operand::Slot(s, off) => Operand::Slot(sl(*s), *off),
            o => o.clone(),
        }
    };
    for b in &g.blocks {
        let mut insts = Vec::new();
        for i in &b.insts {
            insts.push(match i {
                Inst::Mov { dst, src } => Inst::Mov { dst: r(*dst), src: map_op(src) },
                Inst::Bin { op, dst, a, b } => Inst::Bin { op: *op, dst: r(*dst), a: map_op(a), b: map_op(b) },
                Inst::Un { op, dst, a } => Inst::Un { op: *op, dst: r(*dst), a: map_op(a) },
                Inst::AddWord { minus, signed, dst, a, b } => Inst::AddWord { minus: *minus, signed: *signed, dst: r(*dst), a: map_op(a), b: map_op(b) },
                Inst::MulWide { signed, dst, a, b } => Inst::MulWide { signed: *signed, dst: r(*dst), a: map_op(a), b: map_op(b) },
                Inst::Cmp { cc, ty, dst, a, b } => Inst::Cmp { cc: *cc, ty: *ty, dst: r(*dst), a: map_op(a), b: map_op(b) },
                Inst::Conv { kind, dst, src, from } => Inst::Conv { kind: *kind, dst: r(*dst), src: map_op(src), from: *from },
                Inst::Load { dst, addr, volatile } => Inst::Load { dst: r(*dst), addr: map_addr(addr), volatile: *volatile },
                Inst::Store { addr, src, ty, volatile } => Inst::Store { addr: map_addr(addr), src: map_op(src), ty: *ty, volatile: *volatile },
                Inst::Lea { dst, addr } => Inst::Lea { dst: r(*dst), addr: map_addr(addr) },
                Inst::Call { dst, callee, args, arg_tys, arg_kinds, sret, place } => Inst::Call {
                    place: from(*place),
                    arg_kinds: arg_kinds.clone(),
                    dst: dst.map(r),
                    callee: match callee {
                        Callee::Direct(n) => Callee::Direct(n.clone()),
                        Callee::Indirect(o) => Callee::Indirect(map_op(o)),
                    },
                    args: args.iter().map(map_op).collect(),
                    arg_tys: arg_tys.clone(),
                    sret: sret.as_ref().map(map_addr),
                },
                Inst::Memcpy { dst, src, size } => Inst::Memcpy { dst: map_addr(dst), src: map_addr(src), size: *size },
                Inst::Memset { dst, val, size } => Inst::Memset { dst: map_addr(dst), val: *val, size: *size },
            });
        }
        let bl = |x: BlockId| BlockId(x.0 + bbase);
        let term = match &b.term {
            Term::Jmp(t) => Term::Jmp(bl(*t)),
            Term::Br { cond, t, f: fb } => Term::Br { cond: map_op(cond), t: bl(*t), f: bl(*fb) },
            Term::BrCmp { cc, ty, a, b: bo, t, f: fb } => Term::BrCmp { cc: *cc, ty: *ty, a: map_op(a), b: map_op(bo), t: bl(*t), f: bl(*fb) },
            Term::Switch { val, ty, cases, default } => {
                Term::Switch { val: map_op(val), ty: *ty, cases: cases.iter().map(|(v, t)| (*v, bl(*t))).collect(), default: bl(*default) }
            }
            Term::Ret(v) => {
                if let (Some(d), Some(v)) = (dst, v) {
                    insts.push(Inst::Mov { dst: d, src: map_op(v) });
                }
                Term::Jmp(cont)
            }
            Term::Unreachable => Term::Unreachable,
        };
        f.blocks.push(Block { insts, term, place: from(b.place) });
    }
}

/// Drops the functions and variables that nothing left in the program needs.
/// `public` holds the names that code outside it may use, when that is known.
pub fn remove_dead(m: &mut Module, public: Option<&HashSet<String>>) {
    let known = |n: &str| public.is_none_or(|p| p.contains(n));
    let mut work: Vec<&str> = m.funcs.iter().filter(|f| f.exported || f.interrupt || f.name == "main").map(|f| f.name.as_str()).collect();
    work.extend(m.globals.iter().filter(|g| g.exported && known(&g.name)).map(|g| g.name.as_str()));
    let funcs: HashMap<&str, &Func> = m.funcs.iter().map(|f| (f.name.as_str(), f)).collect();
    let globals: HashMap<&str, &Global> = m.globals.iter().map(|g| (g.name.as_str(), g)).collect();
    let mut needed: HashSet<String> = HashSet::new();
    while let Some(name) = work.pop() {
        if !needed.insert(name.into()) {
            continue;
        }
        let relocs = globals.get(name).and_then(|g| g.init.as_ref());
        work.extend(relocs.iter().flat_map(|i| &i.1).map(|r| r.target.as_str()));
        let mut operand = |o: &Operand| {
            if let Operand::Global(g, _) = o {
                work.extend(globals.get(g.as_str()).map(|g| g.name.as_str()).or(funcs.get(g.as_str()).map(|f| f.name.as_str())));
            }
        };
        let blocks = funcs.get(name).map_or(&[][..], |f| &f.blocks);
        blocks.iter().flat_map(|b| b.insts.iter().flat_map(|i| i.operands()).chain(b.term.operands())).for_each(&mut operand);
        for i in blocks.iter().flat_map(|b| &b.insts) {
            let mut at = |a: &Addr| {
                if let Base::Global(g) = &a.base {
                    work.extend(globals.get(g.as_str()).map(|g| g.name.as_str()));
                }
            };
            match i {
                Inst::Load { addr, .. } | Inst::Store { addr, .. } | Inst::Lea { addr, .. } | Inst::Memset { dst: addr, .. } => at(addr),
                Inst::Memcpy { dst, src, .. } => [dst, src].into_iter().for_each(at),
                Inst::Call { callee, sret, .. } => {
                    sret.iter().for_each(at);
                    if let Callee::Direct(n) = callee {
                        work.extend(funcs.get(n.as_str()).map(|f| f.name.as_str()));
                    }
                }
                _ => {}
            }
        }
    }
    drop((funcs, globals));
    m.funcs.retain(|f| needed.contains(&f.name));
    m.globals.retain(|g| g.init.is_none() || needed.contains(&g.name));
}
