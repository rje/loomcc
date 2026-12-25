//! Pointers of 16 bits.
//!
//! A pointer has 24 bits, and goes through three bytes of direct page:
//! `ldy #5; lda [p],y`. But the variables and frames of a C program are all in
//! bank $7E, which is where the data bank register points. A pointer to one is
//! an offset in that bank, and that may be in an index register:
//! `lda 5,x`. What is found here, over the whole program, is which pointers
//! never point anywhere else. They become registers of 16 bits, and as bases
//! of addresses near pointers (see `Base::Reg`).
//!
//! Null is offset 0: no variable is there.

use loomcc_ir::*;
use std::collections::{HashMap, HashSet};

/// What a pointer may be; no bits: it is never set.
type Kinds = u8;
const NEAR: Kinds = 1;
const NULL: Kinds = 2;
const FAR: Kinds = 4;

fn good(k: Kinds) -> bool {
    k & NEAR != 0 && k & FAR == 0
}

struct Facts<'a> {
    /// The variables in bank $7E.
    near: HashSet<&'a str>,
    /// What each register that is a pointer may be, by function.
    regs: Vec<Vec<Kinds>>,
    /// What each function returns.
    rets: Vec<Kinds>,
    /// Pointers in variables that nothing but loads and stores by name touch.
    vars: HashMap<(&'a str, i64), Kinds>,
}

impl<'a> Facts<'a> {
    fn operand(&self, f: usize, o: &Operand) -> Kinds {
        match o {
            Operand::Reg(r) => self.regs[f][r.0 as usize],
            Operand::Imm(0) => NULL,
            Operand::Imm(_) => FAR,
            Operand::Global(g, _) if self.near.contains(g.as_str()) => NEAR,
            Operand::Global(..) => FAR,
            Operand::Slot(..) => NEAR,
        }
    }

    /// A pointer so far from this one: nothing is known of what is near null.
    fn moved(k: Kinds) -> Kinds {
        match k {
            NULL => FAR,
            k => k,
        }
    }

    fn base(&self, f: usize, b: &Base) -> Kinds {
        match b {
            Base::Global(g) if self.near.contains(g.as_str()) => NEAR,
            Base::Slot(_) => NEAR,
            Base::Reg(p) => Self::moved(self.regs[f][p.0 as usize]),
            _ => FAR,
        }
    }

    fn var(&self, a: &'a Addr) -> Option<(&'a str, i64)> {
        match (&a.base, a.index) {
            (Base::Global(g), None) if self.vars.contains_key(&(g.as_str(), a.offset)) => Some((g, a.offset)),
            _ => None,
        }
    }
}

/// The pointers in static variables that are only ever loaded and stored
/// whole and by name.
fn plain_vars<'a>(m: &'a Module, visible: &dyn Fn(&str) -> bool) -> HashMap<(&'a str, i64), Kinds> {
    let mut parts: HashMap<&str, Vec<(i64, i64, bool)>> = HashMap::new();
    for g in &m.globals {
        let empty = g.init.as_ref().is_some_and(|(bytes, relocs)| relocs.is_empty() && bytes.iter().all(|b| *b == 0));
        if g.section == Section::Bss && empty && !(g.exported && visible(&g.name)) {
            parts.insert(&g.name, vec![]);
        }
    }
    let mut lost = HashSet::new();
    for f in &m.funcs {
        for b in &f.blocks {
            for i in &b.insts {
                let (at, ty) = match i {
                    Inst::Load { dst, addr, .. } => (Some(addr), f.ty(*dst)),
                    Inst::Store { addr, ty, .. } => (Some(addr), *ty),
                    _ => (None, IrTy::Ptr),
                };
                if let Some(Addr { base: Base::Global(g), index: None, offset, .. }) = at {
                    if let Some(p) = parts.get_mut(g.as_str()) {
                        p.push((*offset, ty.size() as i64, ty == IrTy::Ptr));
                    }
                }
                each_name(i, &mut |g, plain| {
                    if !plain {
                        lost.insert(g.to_string());
                    }
                });
            }
            b.term.operands().iter().for_each(|o| {
                if let Operand::Global(g, _) = o {
                    lost.insert(g.clone());
                }
            });
        }
    }
    let relocated = m.globals.iter().filter_map(|g| g.init.as_ref()).flat_map(|(_, r)| r).map(|r| r.target.clone());
    lost.extend(relocated);
    let mut out = HashMap::new();
    for (g, p) in parts {
        if lost.contains(g) {
            continue;
        }
        for &(o, _, ptr) in &p {
            if ptr && p.iter().all(|&(q, n, also)| q == o && also || q + n <= o || q >= o + 4) {
                // It starts as null.
                out.insert((g, o), NULL);
            }
        }
    }
    out
}

/// The symbols an instruction names, and whether only as the place of a load
/// or store without an index.
fn each_name<'a>(i: &'a Inst, to: &mut dyn FnMut(&'a str, bool)) {
    let mut op = |o: &'a Operand| {
        if let Operand::Global(g, _) = o {
            to(g, false);
        }
    };
    match i {
        Inst::Mov { src, .. } | Inst::Conv { src, .. } | Inst::Un { a: src, .. } | Inst::Store { src, .. } => op(src),
        Inst::Bin { a, b, .. } | Inst::Cmp { a, b, .. } => {
            op(a);
            op(b);
        }
        Inst::Call { callee, args, .. } => {
            args.iter().for_each(&mut op);
            if let Callee::Indirect(o) = callee {
                op(o);
            }
        }
        _ => {}
    }
    let mut at = |a: &'a Addr, plain: bool| {
        if let Base::Global(g) = &a.base {
            to(g, plain && a.index.is_none());
        }
    };
    match i {
        Inst::Load { addr, .. } | Inst::Store { addr, .. } => at(addr, true),
        Inst::Lea { addr, .. } | Inst::Call { sret: Some(addr), .. } | Inst::Memset { dst: addr, .. } => at(addr, false),
        Inst::Memcpy { dst, src, .. } => {
            at(dst, false);
            at(src, false);
        }
        _ => {}
    }
}

/// Functions whose address is in tables that code only loads from, by name:
/// all calls through a pointer that reach them are in the program.
fn captive(m: &Module, visible: &dyn Fn(&str) -> bool) -> HashSet<String> {
    let mut loose: HashSet<&str> = HashSet::new();
    for f in &m.funcs {
        for b in &f.blocks {
            for i in &b.insts {
                let load = matches!(i, Inst::Load { .. });
                each_name(i, &mut |g, _| {
                    if !load {
                        loose.insert(g);
                    }
                });
            }
            b.term.operands().iter().for_each(|o| {
                if let Operand::Global(g, _) = o {
                    loose.insert(g);
                }
            });
        }
    }
    let mut kept: HashSet<String> = m.funcs.iter().map(|f| f.name.clone()).filter(|n| !loose.contains(n.as_str())).collect();
    for g in &m.globals {
        let Some((_, relocs)) = &g.init else { continue };
        if loose.contains(g.name.as_str()) || g.exported && visible(&g.name) || relocs.iter().any(|r| r.target == g.name) {
            relocs.iter().for_each(|r| {
                kept.remove(&r.target);
            });
        }
    }
    kept
}

pub fn shorten_pointers(m: &mut Module, visible: &dyn Fn(&str) -> bool) {
    let index: HashMap<String, usize> = m.funcs.iter().enumerate().map(|(k, f)| (f.name.clone(), k)).collect();
    let kept = captive(m, visible);
    // Who may call each function with what: only calls that are seen here?
    // (One with a loop back to its start has no place to cut a pointer short.)
    let once = |f: &Func| f.preds()[0].is_empty();
    let inside = |f: &Func| own(&Func { address_taken: false, ..f.clone() }) && kept.contains(&f.name) && once(f);
    let closed: Vec<bool> = m.funcs.iter().map(|f| own(f) || inside(f)).collect();
    let vars = plain_vars(m, visible);
    let mut doubt: Vec<HashSet<VReg>> = vec![HashSet::new(); m.funcs.len()];
    // Functions that return null to someone who wants a whole pointer.
    let mut doubt_ret = vec![false; m.funcs.len()];
    let (regs, rets, whole) = loop {
        let facts = solve(m, &index, &closed, &doubt, &doubt_ret, &vars);
        // Null as a near pointer cannot be made whole again; nor is there
        // anything to gain.
        let mut more = false;
        let mut whole: HashSet<(String, i64)> = HashSet::new();
        for (fi, f) in m.funcs.iter().enumerate() {
            for i in f.blocks.iter().flat_map(|b| &b.insts) {
                if let Inst::Load { dst, addr, .. } = i {
                    if let Some((g, o)) = facts.var(addr).filter(|_| !good(facts.regs[fi][dst.0 as usize])) {
                        whole.insert((g.to_string(), o));
                    }
                }
                if let Inst::Call { dst: Some(d), callee: Callee::Direct(n), .. } = i {
                    if f.ty(*d) == IrTy::Ptr && !good(facts.regs[fi][d.0 as usize]) {
                        if let Some(&j) = index.get(n).filter(|j| good(facts.rets[**j]) && facts.rets[**j] & NULL != 0) {
                            doubt_ret[j] = true;
                            more = true;
                        }
                    }
                }
            }
        }
        for (fi, f) in m.funcs.iter().enumerate() {
            let mut ask = |o: &Operand| {
                if let Operand::Reg(r) = o {
                    let k = facts.regs[fi][r.0 as usize];
                    if good(k) && k & NULL != 0 && doubt[fi].insert(*r) {
                        more = true;
                    }
                }
            };
            for b in &f.blocks {
                for i in &b.insts {
                    wants_whole(m, &facts, &index, fi, i, &whole).iter().for_each(&mut ask);
                }
                match &b.term {
                    Term::BrCmp { cc, ty: IrTy::Ptr, a, b, .. } if !comparable(&facts, fi, *cc, a, b) => {
                        ask(a);
                        ask(b);
                    }
                    Term::Ret(Some(o)) if f.ret == Some(IrTy::Ptr) && !(own(f) && good(facts.rets[fi])) => ask(o),
                    Term::Switch { val, .. } => ask(val),
                    _ => {}
                }
            }
        }
        if !more {
            let vars: HashMap<(String, i64), bool> = facts.vars.iter().map(|((g, o), k)| ((g.to_string(), *o), good(*k))).collect();
            let low: HashSet<(String, i64)> = vars.into_iter().filter(|(v, ok)| *ok && !whole.contains(v)).map(|(v, _)| v).collect();
            break (facts.regs, facts.rets, low);
        }
    };
    rewrite(m, &index, &regs, &rets, &whole);
}

/// A function that is only called by name, and from here: how it takes and
/// returns pointers may change.
fn own(f: &Func) -> bool {
    !(f.exported || f.address_taken || f.variadic || f.interrupt || f.name == "main")
}

fn solve<'a>(
    m: &'a Module,
    index: &HashMap<String, usize>,
    closed: &[bool],
    doubt: &[HashSet<VReg>],
    doubt_ret: &[bool],
    vars: &HashMap<(&'a str, i64), Kinds>,
) -> Facts<'a> {
    let near = m.globals.iter().filter(|g| g.init.is_some() && g.section == Section::Bss).map(|g| g.name.as_str()).collect();
    let mut s = Facts { near, regs: m.funcs.iter().map(|f| vec![0; f.vregs.len()]).collect(), rets: vec![0; m.funcs.len()], vars: vars.clone() };
    for (fi, f) in m.funcs.iter().enumerate() {
        if doubt_ret[fi] {
            s.rets[fi] = FAR;
        }
        let params = f.param_regs.iter().flatten().filter(|_| !closed[fi]).chain(&f.sret_reg).chain(&doubt[fi]);
        params.for_each(|r| s.regs[fi][r.0 as usize] = FAR);
    }
    let called: Vec<usize> = (0..m.funcs.len()).filter(|&j| m.funcs[j].address_taken && closed[j]).collect();
    loop {
        let mut news = false;
        let mut add = |at: &mut Kinds, k: Kinds| {
            news |= *at | k != *at;
            *at |= k;
        };
        for (fi, f) in m.funcs.iter().enumerate() {
            for b in &f.blocks {
                for i in &b.insts {
                    if let Inst::Call { callee, args, arg_kinds, .. } = i {
                        let to = match callee {
                            Callee::Direct(n) => index.get(n).copied().into_iter().collect(),
                            Callee::Indirect(_) => called.iter().copied().filter(|&j| m.funcs[j].params == *arg_kinds).collect::<Vec<_>>(),
                        };
                        for (n, a) in args.iter().enumerate() {
                            let k = s.operand(fi, a);
                            for &j in &to {
                                if let Some(Some(r)) = m.funcs[j].param_regs.get(n) {
                                    add(&mut s.regs[j][r.0 as usize], k);
                                }
                            }
                        }
                    }
                    if let Inst::Store { addr, src, ty: IrTy::Ptr, .. } = i {
                        if let Some(v) = s.var(addr) {
                            let k = s.operand(fi, src);
                            add(s.vars.get_mut(&v).unwrap(), k);
                        }
                    }
                    let Some(d) = i.def().filter(|d| f.ty(*d) == IrTy::Ptr) else { continue };
                    let k = match i {
                        Inst::Mov { src, .. } => s.operand(fi, src),
                        Inst::Lea { addr, .. } => s.base(fi, &addr.base),
                        Inst::Bin { op: BinOp::Add | BinOp::Sub, a, .. } => Facts::moved(s.operand(fi, a)),
                        Inst::Load { addr, .. } => s.var(addr).map_or(FAR, |v| s.vars[&v]),
                        Inst::Call { callee: Callee::Direct(n), .. } => index.get(n).filter(|j| own(&m.funcs[**j])).map_or(FAR, |&j| s.rets[j]),
                        _ => FAR,
                    };
                    add(&mut s.regs[fi][d.0 as usize], k);
                }
                if let (Term::Ret(Some(o)), Some(IrTy::Ptr)) = (&b.term, f.ret) {
                    let k = s.operand(fi, o);
                    add(&mut s.rets[fi], k);
                }
            }
        }
        if !news {
            return s;
        }
    }
}

/// Can the comparison do with offsets? (Which of two pointers is the lower
/// one is asked of their offsets anyway.)
fn comparable(s: &Facts, f: usize, cc: Cond, a: &Operand, b: &Operand) -> bool {
    let short = |o: &Operand| matches!(o, Operand::Reg(_)) && good(s.operand(f, o));
    let known = |o: &Operand| short(o) || !matches!(o, Operand::Reg(_)) && s.operand(f, o) != FAR;
    (short(a) || short(b)) && (known(a) && known(b) || !matches!(cc, Cond::Eq | Cond::Ne))
}

/// The pointers that an instruction needs with their bank.
fn wants_whole(m: &Module, s: &Facts, index: &HashMap<String, usize>, f: usize, i: &Inst, whole: &HashSet<(String, i64)>) -> Vec<Operand> {
    let ty = |r: &VReg| m.funcs[f].ty(*r);
    let far = |d: &VReg| ty(d) == IrTy::Ptr && !good(s.regs[f][d.0 as usize]);
    match i {
        Inst::Mov { dst, src } if far(dst) => vec![src.clone()],
        Inst::Bin { dst, a, .. } if far(dst) => vec![a.clone()],
        Inst::Lea { dst, addr: Addr { base: Base::Reg(p), .. } } if far(dst) => vec![Operand::Reg(*p)],
        Inst::Cmp { cc, ty: IrTy::Ptr, a, b, .. } if !comparable(s, f, *cc, a, b) => vec![a.clone(), b.clone()],
        Inst::Conv { dst, src, from: IrTy::Ptr, .. } if ty(dst).size() > 2 => vec![src.clone()],
        Inst::Store { addr, src, ty: IrTy::Ptr, .. } => match s.var(addr) {
            Some((g, o)) if !whole.contains(&(g.to_string(), o)) => vec![],
            _ => vec![src.clone()],
        },
        Inst::Call { callee, args, .. } => {
            let to = match callee {
                Callee::Direct(n) => index.get(n).copied(),
                Callee::Indirect(_) => None,
            };
            let short = |n: usize| to.is_some_and(|j| shortened(&m.funcs[j], &s.regs[j], n));
            let rest = args.iter().enumerate().filter(|(n, _)| !short(*n)).map(|(_, a)| a.clone());
            rest.chain(if let Callee::Indirect(o) = callee { Some(o.clone()) } else { None }).collect()
        }
        _ => vec![],
    }
}

/// Does the function take its `n`th argument as a near pointer?
fn shortened(f: &Func, regs: &[Kinds], n: usize) -> bool {
    let is_ptr = matches!(f.params.get(n), Some(ParamKind::Scalar(IrTy::Ptr)));
    own(f) && is_ptr && f.param_regs[n].is_some_and(|r| good(regs[r.0 as usize]))
}

/// One function being rewritten.
struct Rewriter<'a> {
    f: &'a mut Func,
    /// The register for each pointer that gets a short one.
    short: Vec<Option<VReg>>,
    out: Vec<Inst>,
}

impl Rewriter<'_> {
    fn is_short(&self, o: &Operand) -> bool {
        matches!(o, Operand::Reg(r) if self.short[r.0 as usize].is_some())
    }

    /// The offset of a pointer.
    fn low(&mut self, o: &Operand) -> Operand {
        match o {
            Operand::Reg(r) => match self.short.get(r.0 as usize).copied().flatten() {
                Some(t) => Operand::Reg(t),
                None => {
                    let t = self.f.new_vreg(IrTy::I16);
                    self.out.push(Inst::Conv { kind: ConvKind::Trunc, dst: t, src: o.clone(), from: IrTy::Ptr });
                    Operand::Reg(t)
                }
            },
            Operand::Imm(v) => Operand::Imm(v & 0xffff),
            Operand::Global(..) | Operand::Slot(..) => o.clone(),
        }
    }

    /// A pointer with its bank.
    fn full(&mut self, o: &mut Operand) {
        if let Operand::Reg(r) = o {
            if let Some(t) = self.short.get(r.0 as usize).copied().flatten() {
                let q = self.f.new_vreg(IrTy::Ptr);
                let addr = Addr { base: Base::Reg(t), offset: 0, index: None, place: Place::default() };
                self.out.push(Inst::Lea { dst: q, addr });
                *o = Operand::Reg(q);
            }
        }
    }

    fn addr(&self, a: &mut Addr) {
        if let Base::Reg(p) = a.base {
            a.base = Base::Reg(self.short.get(p.0 as usize).copied().flatten().unwrap_or(p));
        }
    }

    /// The condition for offsets, which have no sign.
    fn unsigned(cc: Cond) -> Cond {
        match cc {
            Cond::LtS => Cond::LtU,
            Cond::LeS => Cond::LeU,
            Cond::GtS => Cond::GtU,
            Cond::GeS => Cond::GeU,
            cc => cc,
        }
    }
}

fn rewrite(m: &mut Module, index: &HashMap<String, usize>, regs: &[Vec<Kinds>], rets: &[Kinds], low: &HashSet<(String, i64)>) {
    let takes: Vec<Vec<bool>> = m.funcs.iter().zip(regs).map(|(f, r)| (0..f.params.len()).map(|n| shortened(f, r, n)).collect()).collect();
    let gives: Vec<bool> = m.funcs.iter().zip(rets).map(|(f, k)| own(f) && f.ret == Some(IrTy::Ptr) && good(*k)).collect();
    let near: HashSet<String> = m.globals.iter().filter(|g| g.init.is_some() && g.section == Section::Bss).map(|g| g.name.clone()).collect();
    let is_low = |a: &Addr| matches!(&a.base, Base::Global(g) if a.index.is_none() && low.contains(&(g.clone(), a.offset)));
    for (fi, f) in m.funcs.iter_mut().enumerate() {
        let short: Vec<Option<VReg>> = (0..regs[fi].len())
            .map(|r| {
                (good(regs[fi][r]) && f.vregs[r] == IrTy::Ptr).then(|| {
                    let t = f.new_vreg(IrTy::I16);
                    f.places[t.0 as usize] = f.places[r];
                    t
                })
            })
            .collect();
        let mut w = Rewriter { f, short, out: vec![] };
        // Parameters: short ones, or cut short here.
        for n in 0..w.f.params.len() {
            let Some(r) = w.f.param_regs[n] else { continue };
            let Some(t) = w.short[r.0 as usize] else { continue };
            if takes[fi][n] {
                w.f.params[n] = ParamKind::Scalar(IrTy::I16);
                w.f.param_regs[n] = Some(t);
            } else {
                w.out.push(Inst::Conv { kind: ConvKind::Trunc, dst: t, src: Operand::Reg(r), from: IrTy::Ptr });
            }
        }
        if gives[fi] {
            w.f.ret = Some(IrTy::I16);
        }
        for b in 0..w.f.blocks.len() {
            for mut i in std::mem::take(&mut w.f.blocks[b].insts) {
                let to = i.def().and_then(|d| w.short.get(d.0 as usize).copied().flatten());
                match &mut i {
                    Inst::Mov { dst, src } => match to {
                        Some(t) => {
                            *src = w.low(src);
                            *dst = t;
                        }
                        None => w.full(src),
                    },
                    Inst::Bin { dst, a, b, .. } => match to {
                        Some(t) => {
                            *a = w.low(a);
                            *dst = t;
                        }
                        None => {
                            w.full(a);
                            w.full(b);
                        }
                    },
                    Inst::Lea { dst, addr } => {
                        w.addr(addr);
                        *dst = to.unwrap_or(*dst);
                    }
                    Inst::Load { dst, addr, .. } => {
                        w.addr(addr);
                        *dst = to.unwrap_or(*dst);
                    }
                    Inst::Store { addr, src, ty, .. } => {
                        w.addr(addr);
                        if *ty == IrTy::Ptr && is_low(addr) {
                            *src = w.low(src);
                            *ty = IrTy::I16;
                        } else {
                            w.full(src);
                        }
                    }
                    Inst::Conv { dst, src, from: IrTy::Ptr, .. } if w.is_short(src) && w.f.ty(*dst).size() <= 2 => {
                        let (dst, src) = (*dst, w.low(src));
                        i = match w.f.ty(dst) {
                            IrTy::I8 => Inst::Conv { kind: ConvKind::Trunc, dst, src, from: IrTy::I16 },
                            _ => Inst::Mov { dst, src },
                        };
                    }
                    Inst::Conv { src, .. } | Inst::Un { a: src, .. } => w.full(src),
                    Inst::Cmp { cc, ty, a, b, .. } => {
                        if *ty == IrTy::Ptr {
                            compare(&mut w, &near, cc, ty, a, b);
                        }
                    }
                    Inst::Call { dst, callee, args, arg_tys, arg_kinds, sret, .. } => {
                        let j = match callee {
                            Callee::Direct(n) => index.get(n),
                            Callee::Indirect(o) => {
                                w.full(o);
                                None
                            }
                        };
                        for (n, a) in args.iter_mut().enumerate() {
                            if j.is_some_and(|&j| takes[j].get(n) == Some(&true)) {
                                *a = w.low(a);
                                arg_tys[n] = IrTy::I16;
                                arg_kinds[n] = ParamKind::Scalar(IrTy::I16);
                            } else {
                                w.full(a);
                            }
                        }
                        if let Some(a) = sret {
                            w.addr(a);
                        }
                        if let Some(d) = dst {
                            *d = to.unwrap_or(*d);
                            if to.is_none() && j.is_some_and(|&j| gives[j]) {
                                // Wanted whole after all.
                                let (q, t) = (*d, w.f.new_vreg(IrTy::I16));
                                *d = t;
                                let addr = Addr { base: Base::Reg(t), offset: 0, index: None, place: Place::default() };
                                w.out.push(i);
                                w.out.push(Inst::Lea { dst: q, addr });
                                continue;
                            }
                        }
                    }
                    Inst::Memcpy { dst, src, .. } => {
                        w.addr(dst);
                        w.addr(src);
                    }
                    Inst::Memset { dst, .. } => w.addr(dst),
                }
                w.out.push(i);
            }
            let mut t = std::mem::replace(&mut w.f.blocks[b].term, Term::Unreachable);
            match &mut t {
                Term::BrCmp { cc, ty, a, b, .. } if *ty == IrTy::Ptr => compare(&mut w, &near, cc, ty, a, b),
                Term::Br { cond, .. } if w.is_short(cond) => *cond = w.low(cond),
                Term::Ret(Some(o)) if gives[fi] => *o = w.low(o),
                Term::Ret(Some(o)) => w.full(o),
                _ => {}
            }
            w.f.blocks[b].term = t;
            w.f.blocks[b].insts = std::mem::take(&mut w.out);
        }
    }
}

fn compare(w: &mut Rewriter, near: &HashSet<String>, cc: &mut Cond, ty: &mut IrTy, a: &mut Operand, b: &mut Operand) {
    let known = |w: &Rewriter, o: &Operand| match o {
        Operand::Reg(_) => w.is_short(o),
        Operand::Imm(v) => *v == 0,
        Operand::Global(g, _) => near.contains(g),
        Operand::Slot(..) => true,
    };
    let some = w.is_short(a) || w.is_short(b);
    if some && (known(w, a) && known(w, b) || !matches!(cc, Cond::Eq | Cond::Ne)) {
        *a = w.low(a);
        *b = w.low(b);
        *cc = Rewriter::unsigned(*cc);
        *ty = IrTy::I16;
    } else {
        w.full(a);
        w.full(b);
    }
}
