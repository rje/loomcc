//! Lowering from sema's typed tree to the IR.

use crate::ir::*;
use loomcc_pp::{Diag, Loc};
use loomcc_sema::hir::{self, ExprKind, GlobalId, Linkage, LocalId, StmtKind};
use loomcc_sema::types::{Ty, TyKind, Types};
use std::collections::{HashMap, HashSet};

/// Lowers checked units into one module (whole program). Statics are made
/// unique per unit; external names are shared.
pub fn lower_units(units: &[hir::Unit]) -> (Module, Vec<(usize, Diag)>) {
    lower_units_prefixed(units, "")
}

/// As `lower_units`, with `prefix` in every private symbol so separately
/// compiled objects never share a static's name.
pub fn lower_units_prefixed(units: &[hir::Unit], prefix: &str) -> (Module, Vec<(usize, Diag)>) {
    let mut m = Module::default();
    let mut diags = Vec::new();
    let clean: String = prefix.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    m.private = format!("lcs{clean}");
    // (A function that the program defines itself is not taken from the runtime.)
    let mut kept: HashSet<String> = HashSet::new();
    for g in units.iter().filter(|u| u.runtime).flat_map(|u| &u.globals) {
        if g.func.is_some() && g.linkage == Linkage::External {
            kept.insert(g.name.clone());
        }
    }
    PREFIX.with(|p| *p.borrow_mut() = clean);
    KEPT.with(|k| *k.borrow_mut() = kept);
    for (ui, u) in units.iter().enumerate() {
        let mut ds = Vec::new();
        lower_unit(u, ui, &mut m, &mut ds);
        m.files.extend(u.files.iter().cloned());
        diags.extend(ds.into_iter().map(|d| (ui, d)));
    }
    // Globals declared in one unit and defined in another: keep the
    // definition.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut globals: Vec<Global> = Vec::new();
    for g in std::mem::take(&mut m.globals) {
        match seen.get(&g.name) {
            Some(&i) => {
                if globals[i].init.is_none() && g.init.is_some() {
                    globals[i] = g;
                } else if globals[i].init.is_some() && g.init.is_some() && g.exported {
                    // Two definitions: tentative definitions merge (keep the
                    // non-zero one).
                    let nonzero = |x: &Global| x.init.as_ref().is_some_and(|(b, r)| b.iter().any(|&v| v != 0) || !r.is_empty());
                    if nonzero(&g) && !nonzero(&globals[i]) {
                        globals[i] = g;
                    }
                }
            }
            None => {
                seen.insert(g.name.clone(), globals.len());
                globals.push(g);
            }
        }
    }
    m.globals = globals;
    let defined: HashSet<String> = m.funcs.iter().map(|f| f.name.clone()).collect();
    let mut ext: Vec<(String, Vec<ParamKind>, Option<IrTy>, bool)> = Vec::new();
    for e in std::mem::take(&mut m.extern_funcs) {
        if !defined.contains(&e.0) && !ext.iter().any(|x| x.0 == e.0) {
            ext.push(e);
        }
    }
    m.extern_funcs = ext;
    // What assembly names is not private any more.
    let named: HashSet<String> = m.asm_names().map(String::from).collect();
    m.globals.iter_mut().filter(|g| named.contains(&g.name)).for_each(|g| g.exported = true);
    m.funcs.iter_mut().filter(|f| named.contains(&f.name)).for_each(|f| f.exported = true);
    // A unit may take the address of a function another unit defines, or make
    // it an interrupt handler: the definition must know, since call-graph
    // analyses (frames, recursion, interrupt copies) read it there.
    let index: HashMap<String, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.clone(), i)).collect();
    for (ui, u) in units.iter().enumerate() {
        for (gi, g) in u.globals.iter().enumerate().filter(|(_, g)| g.is_func) {
            let root = u.interrupt_roots.contains(&g.name);
            if g.address_taken || root {
                if let Some(&i) = index.get(&symbol_name(u, ui, GlobalId(gi as u32))) {
                    m.funcs[i].address_taken |= g.address_taken;
                    m.funcs[i].interrupt |= root;
                }
            }
        }
    }
    (m, diags)
}

thread_local! {
    static PREFIX: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// The functions of the runtime.
    static KEPT: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::new(HashSet::new());
}

/// A function of the runtime has a name of its own in each object: objects
/// may each have one, and PVSnesLib too.
fn runtime_name(name: &str) -> Option<String> {
    let kept = KEPT.with(|k| k.borrow().contains(name));
    kept.then(|| format!("lcs{}m_{}", PREFIX.with(|p| p.borrow().clone()), name.trim_start_matches("lcc_")))
}

/// The assembler symbol for a global.
pub fn symbol_name(unit: &hir::Unit, unit_index: usize, g: GlobalId) -> String {
    let gl = unit.global(g);
    if gl.linkage == Linkage::External {
        runtime_name(&gl.name).unwrap_or_else(|| gl.name.clone())
    } else {
        let clean: String = gl.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
        let pre = PREFIX.with(|p| p.borrow().clone());
        format!("lcs{}{}_{}", pre, unit_index, clean.trim_start_matches('_'))
    }
}

pub fn ir_ty(types: &Types, t: Ty) -> Option<IrTy> {
    match types.kind(t) {
        TyKind::Bool => Some(IrTy::I8),
        TyKind::Int(_) | TyKind::Enum(_) => match types.size(t) {
            1 => Some(IrTy::I8),
            2 => Some(IrTy::I16),
            4 => Some(IrTy::I32),
            _ => None,
        },
        TyKind::Ptr(_) => Some(IrTy::Ptr),
        // (Its bits. Functions of the runtime work with them.)
        TyKind::Float(_) => Some(IrTy::I32),
        _ => None,
    }
}

fn lower_unit(u: &hir::Unit, ui: usize, m: &mut Module, diags: &mut Vec<Diag>) {
    let types = &u.types;
    for (i, g) in u.globals.iter().enumerate() {
        let gid = GlobalId(i as u32);
        let name = symbol_name(u, ui, gid);
        if g.is_func {
            if g.func.is_none() {
                continue;
            }
            continue;
        }
        let size = types.size(g.ty) as u32;
        let section = match g.section {
            hir::Section::Bss => Section::Bss,
            hir::Section::Data => Section::Data,
            hir::Section::Rodata => Section::Rodata,
        };
        let init = if g.defined {
            g.init.as_ref().map(|si| {
                let relocs = si
                    .relocs
                    .iter()
                    .map(|r| DataReloc { offset: r.offset as u32, target: symbol_name(u, ui, r.target), addend: r.addend, width: r.width })
                    .collect();
                (si.bytes.clone(), relocs)
            })
        } else {
            None
        };
        m.globals.push(Global { name, size, align: g.align, section, exported: g.linkage == Linkage::External, init });
    }
    for (i, g) in u.globals.iter().enumerate() {
        let Some(func) = &g.func else { continue };
        let gid = GlobalId(i as u32);
        let mut l = Lowerer::new(u, ui, gid, func, m);
        l.asm = std::mem::take(&mut m.asm);
        l.lower_function();
        m.asm = std::mem::take(&mut l.asm);
        let (f, externs, ds) = l.finish();
        diags.extend(ds);
        for e in externs {
            if !m.extern_funcs.iter().any(|x| x.0 == e.0) {
                m.extern_funcs.push(e);
            }
        }
        m.funcs.push(f);
    }
    for a in &u.asm {
        m.asm.push((None, assembly(u, ui, a)));
    }
}

/// Whether assembly may go to code elsewhere, or uses a macro that might.
fn may_call(text: &str) -> bool {
    const STAYS: &str = "adc and asl bcc bcs beq bit bmi bne bpl bra brl bvc bvs clc cld cli clv cmp cpx cpy dec dex dey eor inc
        inx iny lda ldx ldy lsr mvn mvp nop ora pea pei per pha phb phd phk php phx phy pla plb pld plp plx ply rep rol ror sbc
        sec sed sei sep sta stp stx sty stz tax tay tcd tcs tdc trb tsb tsc tsx txa txs txy tya tyx wai xba xce";
    text.lines().any(|l| {
        let l = l.split(';').next().unwrap().to_ascii_lowercase();
        let mut words = l.split_whitespace().filter(|w| !w.ends_with(':') && !w.chars().all(|c| "+-_".contains(c)));
        words.next().is_some_and(|w| !w.starts_with('.') && !STAYS.split_whitespace().any(|s| w.split('.').next() == Some(s)))
    })
}

fn assembly(u: &hir::Unit, ui: usize, a: &hir::Assembly) -> String {
    let part = |p: &hir::AsmPart| match p {
        hir::AsmPart::Text(t) => t.clone(),
        hir::AsmPart::Symbol(g) => symbol_name(u, ui, *g),
    };
    a.iter().map(part).collect()
}

#[derive(Clone, Debug)]
enum Home {
    Reg(VReg),
    Slot(SlotId),
    Global(String),
}

#[derive(Clone, Debug)]
enum LV {
    Reg(VReg),
    Mem(Addr, MemTy, bool),
    /// Bit-field: unit address, bit, width, unit type, signed, volatile.
    Bit(Addr, u32, u32, IrTy, bool, bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum MemTy {
    Scalar(IrTy),
    Agg(u32),
}

struct Lowerer<'a> {
    u: &'a hir::Unit,
    ui: usize,
    hf: &'a hir::Function,
    f: Func,
    cur: BlockId,
    homes: Vec<Option<Home>>,
    breaks: Vec<BlockId>,
    continues: Vec<BlockId>,
    cases: Vec<Vec<BlockId>>,
    labels: HashMap<String, BlockId>,
    externs: Vec<(String, Vec<ParamKind>, Option<IrTy>, bool)>,
    /// The module's `asm`.
    asm: Vec<(Option<String>, String)>,
    diags: Vec<Diag>,
    ret_ty: Ty,
    /// In a variadic function, a pointer to the first variable argument.
    va_first: Option<VReg>,
    /// The number of the unit's first file, if places are wanted.
    files: Option<u32>,
    /// The expression or statement at hand.
    place: Place,
}

impl<'a> Lowerer<'a> {
    fn new(u: &'a hir::Unit, ui: usize, gid: GlobalId, hf: &'a hir::Function, m: &Module) -> Lowerer<'a> {
        let g = u.global(gid);
        let sig = u.types.sig(g.ty).unwrap().clone();
        let f = Func {
            name: symbol_name(u, ui, gid),
            exported: g.linkage == Linkage::External && runtime_name(&g.name).is_none(),
            params: Vec::new(),
            param_regs: Vec::new(),
            param_slots: Vec::new(),
            ret: ir_ty(&u.types, sig.ret),
            sret: if u.types.is_record(sig.ret) { Some(u.types.size(sig.ret) as u32) } else { None },
            sret_reg: None,
            vregs: Vec::new(),
            slots: Vec::new(),
            blocks: vec![Block { insts: vec![], term: Term::Unreachable, place: Place::default() }],
            interrupt: hf.interrupt,
            variadic: hf.variadic,
            address_taken: g.address_taken,
            signed: Vec::new(),
            places: Vec::new(),
        };
        Lowerer {
            u,
            ui,
            hf,
            f,
            cur: BlockId(0),
            homes: vec![None; hf.locals.len()],
            breaks: vec![],
            continues: vec![],
            cases: vec![],
            labels: HashMap::new(),
            externs: vec![],
            asm: vec![],
            diags: vec![],
            ret_ty: sig.ret,
            va_first: None,
            files: (!u.files.is_empty()).then_some(m.files.len() as u32),
            place: Place::default(),
        }
    }

    fn finish(self) -> (Func, Vec<(String, Vec<ParamKind>, Option<IrTy>, bool)>, Vec<Diag>) {
        (self.f, self.externs, self.diags)
    }

    fn types(&self) -> &'a Types {
        &self.u.types
    }

    fn error(&mut self, loc: Loc, msg: impl Into<String>) {
        self.diags.push(Diag::error(loc, msg));
    }

    /// Has the runtime work with floating-point numbers.
    fn runtime(&mut self, name: &str, args: Vec<Operand>, ret: IrTy) -> Operand {
        let name = runtime_name(name).unwrap_or_else(|| name.to_string());
        let kinds = vec![ParamKind::Scalar(IrTy::I32); args.len()];
        if !self.externs.iter().any(|e| e.0 == name) {
            self.externs.push((name.clone(), kinds.clone(), Some(ret), false));
        }
        let d = self.vreg(ret);
        let arg_tys = vec![IrTy::I32; args.len()];
        self.emit(Inst::Call { dst: Some(d), callee: Callee::Direct(name), args, arg_tys, arg_kinds: kinds, sret: None, place: self.place });
        Operand::Reg(d)
    }

    fn float_binary(&mut self, op: hir::BinOp, a: Operand, b: Operand, loc: Loc) -> Operand {
        let bits = |f: f32| Operand::Imm(f.to_bits() as i64);
        let name = match op {
            hir::BinOp::Add => "lcc_fadd",
            hir::BinOp::Sub => "lcc_fsub",
            hir::BinOp::Mul => "lcc_fmul",
            hir::BinOp::Div => {
                // By a power of two: a multiplication says the same, and sooner.
                if let Operand::Imm(v) = b {
                    let by = f32::from_bits(v as u32);
                    if by.is_normal() && by.to_bits() & 0x7f_ffff == 0 && by.recip().is_normal() {
                        return self.runtime("lcc_fmul", vec![a, bits(by.recip())], IrTy::I32);
                    }
                }
                "lcc_fdiv"
            }
            _ => {
                self.error(loc, "no such operation on floating-point numbers");
                return Operand::Imm(0);
            }
        };
        self.runtime(name, vec![a, b], IrTy::I32)
    }

    /// How to ask for `a op b`: a comparison of the result with a number.
    fn float_cmp(&mut self, op: hir::CmpOp, a: Operand, b: Operand) -> (Cond, Operand, Operand) {
        let r = self.runtime("lcc_fcmp", vec![a, b], IrTy::I16);
        // (2: one of them is not a number, and only `!=` holds.)
        let (cc, k) = match op {
            hir::CmpOp::Eq => (Cond::Eq, 0),
            hir::CmpOp::Ne => (Cond::Ne, 0),
            hir::CmpOp::Lt => (Cond::LtS, 0),
            hir::CmpOp::Le => (Cond::LeS, 0),
            hir::CmpOp::Gt => (Cond::Eq, 1),
            hir::CmpOp::Ge => (Cond::LtU, 2),
        };
        (cc, r, Operand::Imm(k))
    }

    /// 0 for 0.0 and -0.0 alone.
    fn float_size(&mut self, v: Operand) -> Operand {
        let d = self.vreg(IrTy::I32);
        self.emit(Inst::Bin { op: BinOp::And, dst: d, a: v, b: Operand::Imm(0x7fff_ffff) });
        Operand::Reg(d)
    }

    fn ity(&mut self, t: Ty, loc: Loc) -> IrTy {
        match ir_ty(self.types(), t) {
            Some(i) => i,
            None => {
                let d = self.types().display(t);
                self.error(loc, format!("type '{}' is not supported by the 65816 backend", d));
                IrTy::I16
            }
        }
    }

    fn new_block(&mut self) -> BlockId {
        self.f.blocks.push(Block { insts: vec![], term: Term::Unreachable, place: Place::default() });
        BlockId((self.f.blocks.len() - 1) as u32)
    }

    fn at(&mut self, loc: Loc) {
        if let Some(first) = self.files {
            self.place = Place::new(first + loc.file, loc.line).or(self.place);
        }
    }

    fn emit(&mut self, mut i: Inst) {
        i.set_place(self.place);
        if let Some(d) = i.def() {
            self.f.places[d.0 as usize] = self.place;
        }
        self.f.blocks[self.cur.0 as usize].insts.push(i);
    }

    fn terminate(&mut self, t: Term) {
        let b = &mut self.f.blocks[self.cur.0 as usize];
        if matches!(b.term, Term::Unreachable) {
            b.term = t;
            b.place = self.place;
        }
    }

    /// Ends the current block with `t` and continues in a fresh block
    /// (unreachable unless something jumps there).
    fn seal(&mut self, t: Term) {
        self.terminate(t);
        self.cur = self.new_block();
    }

    fn switch_to(&mut self, b: BlockId) {
        self.terminate(Term::Jmp(b));
        self.cur = b;
    }

    fn vreg(&mut self, t: IrTy) -> VReg {
        self.f.new_vreg(t)
    }

    fn slot(&mut self, size: u32, align: u32, name: &str) -> SlotId {
        self.f.slots.push(Slot { size: size.max(1), align, name: name.to_string() });
        SlotId((self.f.slots.len() - 1) as u32)
    }

    fn sym(&self, g: GlobalId) -> String {
        symbol_name(self.u, self.ui, g)
    }

    // ------------------------------------------------------------------ functions

    fn lower_function(&mut self) {
        // Parameters.
        for (pi, &lid) in self.hf.params.iter().enumerate() {
            let l = &self.hf.locals[lid.0 as usize];
            let _ = pi;
            if let Some(it) = ir_ty(self.types(), l.ty) {
                let r = self.vreg(it);
                if self.types().is_signed(l.ty) {
                    self.f.signed[r.0 as usize] = true;
                }
                self.f.params.push(ParamKind::Scalar(it));
                self.f.param_regs.push(Some(r));
                self.f.param_slots.push(None);
                if l.address_taken {
                    let size = self.types().size(l.ty) as u32;
                    let align = self.types().align(l.ty) as u32;
                    let s = self.slot(size, align, &l.name);
                    self.emit(Inst::Store {
                        addr: Addr { base: Base::Slot(s), offset: 0, index: None, place: Place::default() },
                        src: Operand::Reg(r),
                        ty: it,
                        volatile: false,
                    });
                    self.homes[lid.0 as usize] = Some(Home::Slot(s));
                } else {
                    self.homes[lid.0 as usize] = Some(Home::Reg(r));
                }
            } else if self.types().is_record(l.ty) {
                let size = self.types().size(l.ty) as u32;
                let align = self.types().align(l.ty) as u32;
                let s = self.slot(size, align, &l.name);
                self.f.params.push(ParamKind::Aggregate(size));
                self.f.param_regs.push(None);
                self.f.param_slots.push(Some(s));
                self.homes[lid.0 as usize] = Some(Home::Slot(s));
            } else {
                let d = self.types().display(l.ty);
                self.error(l.loc, format!("parameter type '{}' is not supported", d));
                let r = self.vreg(IrTy::I16);
                self.f.params.push(ParamKind::Scalar(IrTy::I16));
                self.f.param_regs.push(Some(r));
                self.f.param_slots.push(None);
                self.homes[lid.0 as usize] = Some(Home::Reg(r));
            }
        }
        if self.f.variadic {
            // One more parameter: where the variable arguments start. The
            // function's 816-tcc entry computes it, and every call goes there.
            let r = self.vreg(IrTy::Ptr);
            self.f.params.push(ParamKind::Scalar(IrTy::Ptr));
            self.f.param_regs.push(Some(r));
            self.f.param_slots.push(None);
            self.va_first = Some(r);
        }
        if self.f.sret.is_some() {
            let r = self.vreg(IrTy::Ptr);
            self.f.sret_reg = Some(r);
        }
        let body = &self.hf.body;
        self.stmt(body);
        // Falling off the end: return 0 (main's value; any will do elsewhere).
        let ret = self.f.ret.map(|_| Operand::Imm(0));
        let end = self.cur.0 as usize;
        let open = matches!(self.f.blocks[end].term, Term::Unreachable);
        self.terminate(Term::Ret(ret));
        self.likely_mistakes(open.then_some(end));
        // Unresolved gotos are sema errors; nothing to do here.
    }

    /// Warns about locals that are read but never set before, and a function
    /// whose end (the block, if anything can get there) returns nothing.
    fn likely_mistakes(&mut self, end: Option<usize>) {
        let unset = crate::verify::never_set_reads(&self.f);
        for (l, h) in self.hf.locals.iter().zip(&self.homes) {
            if matches!(h, Some(Home::Reg(r)) if !l.is_param && unset.contains(r)) {
                self.diags.push(Diag::warning(l.loc, format!("'{}' is read before it has a value", l.name)));
            }
        }
        let asm = |b: &Block| b.insts.iter().any(|i| matches!(i, Inst::Call { callee: Callee::Direct(n), .. } if n.starts_with("lcc_asm_")));
        let Some(end) = end.filter(|_| (self.f.ret.is_some() || self.f.sret.is_some()) && self.f.name != "main") else { return };
        let mut seen = vec![false; self.f.blocks.len()];
        let mut todo = vec![0];
        while let Some(b) = todo.pop() {
            if std::mem::replace(&mut seen[b], true) {
                continue;
            }
            match &self.f.blocks[b].term {
                Term::Br { cond: Operand::Imm(v), t, f } => todo.push(if *v != 0 { t.0 } else { f.0 } as usize),
                t => todo.extend(t.succs().iter().map(|s| s.0 as usize)),
            }
        }
        if seen[end] && !self.f.blocks.iter().any(asm) {
            let g = self.u.globals.iter().find(|g| g.func.as_ref().is_some_and(|f| std::ptr::eq(f, self.hf))).unwrap();
            self.diags.push(Diag::warning(g.loc, format!("'{}' can end without returning a value", g.name)));
        }
    }

    fn home_of(&mut self, lid: LocalId) -> Home {
        if let Some(h) = &self.homes[lid.0 as usize] {
            return h.clone();
        }
        let l = &self.hf.locals[lid.0 as usize];
        let h = if let Some(g) = l.static_global {
            Home::Global(self.sym(g))
        } else if let (Some(it), false) = (ir_ty(self.types(), l.ty), l.address_taken) {
            if self.types().is_volatile(l.ty) {
                // Volatile locals live in memory so every access happens.
                let s = self.slot(it.size(), it.size().min(2), &l.name.clone());
                Home::Slot(s)
            } else {
                let signed = self.types().is_signed(l.ty);
                let r = self.vreg(it);
                self.f.signed[r.0 as usize] = signed;
                Home::Reg(r)
            }
        } else {
            let size = self.types().size(l.ty) as u32;
            let align = self.types().align(l.ty) as u32;
            let name = l.name.clone();
            Home::Slot(self.slot(size, align, &name))
        };
        self.homes[lid.0 as usize] = Some(h.clone());
        h
    }

    // ------------------------------------------------------------------ statements

    fn stmt(&mut self, s: &hir::Stmt) {
        self.at(s.loc);
        match &s.kind {
            StmtKind::Block(v) => {
                for st in v {
                    self.stmt(st);
                }
            }
            StmtKind::Expr(e) => {
                self.effect(e);
            }
            StmtKind::Decl(lid, init) => {
                let _ = self.home_of(*lid);
                for st in init {
                    self.stmt(st);
                }
            }
            StmtKind::If(c, a, b) => {
                let (bt, bf, end) = (self.new_block(), self.new_block(), self.new_block());
                self.cond_branch(c, bt, bf);
                self.cur = bt;
                self.stmt(a);
                self.terminate(Term::Jmp(end));
                self.cur = bf;
                if let Some(b) = b {
                    self.stmt(b);
                }
                self.terminate(Term::Jmp(end));
                self.cur = end;
            }
            StmtKind::While(c, body) => {
                let (head, bodyb, end) = (self.new_block(), self.new_block(), self.new_block());
                self.switch_to(head);
                self.cond_branch(c, bodyb, end);
                self.cur = bodyb;
                self.breaks.push(end);
                self.continues.push(head);
                self.stmt(body);
                self.breaks.pop();
                self.continues.pop();
                self.terminate(Term::Jmp(head));
                self.cur = end;
            }
            StmtKind::DoWhile(body, c) => {
                let (bodyb, cond, end) = (self.new_block(), self.new_block(), self.new_block());
                self.switch_to(bodyb);
                self.breaks.push(end);
                self.continues.push(cond);
                self.stmt(body);
                self.breaks.pop();
                self.continues.pop();
                self.switch_to(cond);
                self.cond_branch(c, bodyb, end);
                self.cur = end;
            }
            StmtKind::For(init, c, step, body) => {
                if let Some(i) = init {
                    self.stmt(i);
                }
                let (head, bodyb, stepb, end) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
                self.switch_to(head);
                match c {
                    Some(c) => self.cond_branch(c, bodyb, end),
                    None => self.terminate(Term::Jmp(bodyb)),
                }
                self.cur = bodyb;
                self.breaks.push(end);
                self.continues.push(stepb);
                self.stmt(body);
                self.breaks.pop();
                self.continues.pop();
                self.switch_to(stepb);
                if let Some(s) = step {
                    self.effect(s);
                }
                self.terminate(Term::Jmp(head));
                self.cur = end;
            }
            StmtKind::Switch(c, body, cases, default) => {
                let ty = self.ity(c.ty, c.loc);
                let v = self.value(c);
                let n = cases.len() + default.map_or(0, |_| 1);
                let blocks: Vec<BlockId> = (0..cases.len() as u32 + default.map_or(0, |_| 1) as u32).map(|_| self.new_block()).collect();
                let _ = n;
                // Case label index -> block: labels are numbered in the order
                // sema met them; map by the label index recorded in cases.
                let mut label_block: HashMap<u32, BlockId> = HashMap::new();
                let mut k = 0;
                for (_, _, idx) in cases {
                    label_block.insert(*idx, blocks[k]);
                    k += 1;
                }
                if let Some(d) = default {
                    label_block.insert(*d, blocks[k]);
                }
                let end = self.new_block();
                let default_block = default.map(|d| label_block[&d]).unwrap_or(end);
                let mut list = Vec::new();
                let mut ranges = Vec::new();
                for (lo, hi, idx) in cases {
                    let b = label_block[idx];
                    if (*hi as i128) - (*lo as i128) < 64 {
                        for v in *lo..=*hi {
                            list.push((v, b));
                        }
                    } else {
                        ranges.push((*lo, *hi, b));
                    }
                }
                // Large ranges become compare chains before the switch.
                for (lo, hi, b) in ranges {
                    let (ok_lo, next) = (self.new_block(), self.new_block());
                    let signed = self.types().is_signed(c.ty);
                    let (ge, le) = if signed { (Cond::GeS, Cond::LeS) } else { (Cond::GeU, Cond::LeU) };
                    self.terminate(Term::BrCmp { cc: ge, ty, a: v.clone(), b: Operand::Imm(lo), t: ok_lo, f: next });
                    self.cur = ok_lo;
                    self.terminate(Term::BrCmp { cc: le, ty, a: v.clone(), b: Operand::Imm(hi), t: b, f: next });
                    self.cur = next;
                }
                self.terminate(Term::Switch { val: v, ty, cases: list, default: default_block });
                let mut idx_blocks: Vec<BlockId> = Vec::new();
                // Keep a lookup from label index to block for CaseLabel.
                let max_idx = label_block.keys().max().copied().unwrap_or(0);
                idx_blocks.resize(max_idx as usize + 1, end);
                for (i, b) in &label_block {
                    idx_blocks[*i as usize] = *b;
                }
                self.cases.push(idx_blocks);
                self.breaks.push(end);
                self.cur = self.new_block(); // unreachable code before the first label
                self.stmt(body);
                self.breaks.pop();
                self.cases.pop();
                self.switch_to(end);
            }
            StmtKind::CaseLabel(idx) => {
                let b = self.cases.last().map(|c| c[*idx as usize]).unwrap();
                self.switch_to(b);
            }
            StmtKind::Label(l) => {
                let b = self.label_block(l);
                self.switch_to(b);
            }
            StmtKind::Asm(a) => {
                let text = assembly(self.u, self.ui, a);
                let there = self.asm.iter().find(|(n, t)| n.is_some() && *t == text).and_then(|(n, _)| n.clone());
                let name = there.unwrap_or_else(|| {
                    let kind = if may_call(&text) { "lcc_asm_calls" } else { "lcc_asm" };
                    let name = format!("{kind}_{}{}", PREFIX.with(|p| p.borrow().clone()), self.asm.len());
                    self.externs.push((name.clone(), vec![], None, false));
                    self.asm.push((Some(name.clone()), text));
                    name
                });
                self.emit(Inst::Call {
                    dst: None,
                    callee: Callee::Direct(name),
                    args: vec![],
                    arg_tys: vec![],
                    arg_kinds: vec![],
                    sret: None,
                    place: self.place,
                });
            }
            StmtKind::Goto(l) => {
                let b = self.label_block(l);
                self.seal(Term::Jmp(b));
            }
            StmtKind::Break => {
                let b = *self.breaks.last().unwrap();
                self.seal(Term::Jmp(b));
            }
            StmtKind::Continue => {
                let b = *self.continues.last().unwrap();
                self.seal(Term::Jmp(b));
            }
            StmtKind::Return(e) => match e {
                None => self.seal(Term::Ret(None)),
                Some(e) => {
                    if self.f.sret.is_some() {
                        let src = self.agg_addr(e);
                        let size = self.f.sret.unwrap();
                        let dst = Addr { base: Base::Reg(self.f.sret_reg.unwrap()), offset: 0, index: None, place: Place::default() };
                        self.emit(Inst::Memcpy { dst, src, size });
                        self.seal(Term::Ret(None));
                    } else {
                        let v = self.value(e);
                        let _ = self.ret_ty;
                        self.seal(Term::Ret(Some(v)));
                    }
                }
            },
            StmtKind::Empty => {}
        }
    }

    fn label_block(&mut self, l: &str) -> BlockId {
        if let Some(b) = self.labels.get(l) {
            return *b;
        }
        let b = self.new_block();
        self.labels.insert(l.to_string(), b);
        b
    }

    // ------------------------------------------------------------------ expressions

    /// Evaluates for side effects only.
    fn effect(&mut self, e: &hir::Expr) {
        self.at(e.loc);
        match &e.kind {
            ExprKind::Cast(inner) if self.types().is_void(e.ty) => self.effect(inner),
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.effect(b);
            }
            ExprKind::IncDec(lv, inc, _, step) => {
                // Post/pre does not matter when the value is unused.
                self.incdec(lv, *inc, true, *step, e.loc);
            }
            ExprKind::Assign(..) | ExprKind::CompoundAssign(..) | ExprKind::PtrCompoundAssign(..) => {
                self.value_or_void(e);
            }
            ExprKind::Call(..) | ExprKind::StmtExpr(..) | ExprKind::ZeroInit(_) | ExprKind::Cond(..) | ExprKind::LogAnd(..) | ExprKind::LogOr(..) => {
                self.value_or_void(e);
            }
            _ => {
                if e.is_lvalue() {
                    // Reading a volatile object is a side effect.
                    if self.types().is_volatile(e.ty) && ir_ty(self.types(), e.ty).is_some() {
                        self.value(e);
                    } else {
                        // Still evaluate subexpressions with effects.
                        self.effect_children(e);
                    }
                } else if !self.types().is_void(e.ty) && ir_ty(self.types(), e.ty).is_some() {
                    self.effect_children(e);
                } else {
                    self.value_or_void(e);
                }
            }
        }
    }

    fn effect_children(&mut self, e: &hir::Expr) {
        match &e.kind {
            ExprKind::Binary(_, a, b) | ExprKind::Cmp(_, a, b) | ExprKind::PtrAdd(a, b, _) | ExprKind::PtrDiff(a, b, _) => {
                self.effect(a);
                self.effect(b);
            }
            ExprKind::Unary(_, a) | ExprKind::Cast(a) | ExprKind::Member(a, _) | ExprKind::AddrOf(a) => self.effect(a),
            ExprKind::Deref(p) => self.effect(p),
            ExprKind::BitField(a, ..) => self.effect(a),
            ExprKind::CompoundLiteral(..) => {
                self.lvalue(e);
            }
            _ => {}
        }
    }

    fn value_or_void(&mut self, e: &hir::Expr) -> Option<Operand> {
        if self.types().is_void(e.ty) {
            match &e.kind {
                ExprKind::Call(..) => {
                    self.call(e, None);
                }
                ExprKind::Cast(inner) => self.effect(inner),
                ExprKind::Comma(a, b) => {
                    self.effect(a);
                    self.value_or_void(b);
                }
                ExprKind::Cond(c, a, b) => {
                    let (bt, bf, end) = (self.new_block(), self.new_block(), self.new_block());
                    self.cond_branch(c, bt, bf);
                    self.cur = bt;
                    self.value_or_void(a);
                    self.terminate(Term::Jmp(end));
                    self.cur = bf;
                    self.value_or_void(b);
                    self.terminate(Term::Jmp(end));
                    self.cur = end;
                }
                ExprKind::StmtExpr(stmts, last) => {
                    for s in stmts {
                        self.stmt(s);
                    }
                    if let Some(l) = last {
                        self.value_or_void(l);
                    }
                }
                ExprKind::ZeroInit(target) => {
                    let (addr, size) = match self.lvalue(target) {
                        LV::Mem(a, MemTy::Agg(n), _) => (Some(a), n),
                        LV::Mem(a, MemTy::Scalar(t), _) => (Some(a), t.size()),
                        LV::Reg(r) => {
                            self.emit(Inst::Mov { dst: r, src: Operand::Imm(0) });
                            (None, 0)
                        }
                        LV::Bit(..) => (None, 0),
                    };
                    if let Some(a) = addr {
                        self.emit(Inst::Memset { dst: a, val: 0, size });
                    }
                }
                ExprKind::VaStart(ap) => {
                    let lv = self.lvalue(ap);
                    let first = self.va_first.map_or(Operand::Imm(0), Operand::Reg);
                    self.store(&lv, first);
                }
                ExprKind::IntConst(_) => {}
                _ => {
                    self.error(e.loc, "unsupported void expression");
                }
            }
            return None;
        }
        if self.types().is_record(e.ty) {
            // Aggregate-valued expression evaluated for effect.
            let _ = self.agg_addr(e);
            return None;
        }
        Some(self.value(e))
    }

    fn is_signed(&self, t: Ty) -> bool {
        self.types().is_signed(t)
    }

    /// The value of a scalar expression.
    fn value(&mut self, e: &hir::Expr) -> Operand {
        let loc = e.loc;
        if e.is_lvalue() {
            if self.types().is_record(e.ty) || self.types().is_array(e.ty) {
                self.error(loc, "aggregate used as a scalar value");
                return Operand::Imm(0);
            }
            let lv = self.lvalue(e);
            return self.load(&lv);
        }
        let ty = e.ty;
        match &e.kind {
            ExprKind::IntConst(v) => {
                let it = self.ity(ty, loc);
                Operand::Imm(it.zext(*v))
            }
            ExprKind::FloatConst(v) => Operand::Imm((*v as f32).to_bits() as i64),
            ExprKind::Binary(op, a, b) if self.types().is_float(ty) => {
                let x = self.value(a);
                let y = self.value(b);
                self.float_binary(*op, x, y, loc)
            }
            ExprKind::Binary(op, a, b) => {
                let it = self.ity(ty, loc);
                let signed = self.is_signed(ty);
                let bop = match op {
                    hir::BinOp::Add => BinOp::Add,
                    hir::BinOp::Sub => BinOp::Sub,
                    hir::BinOp::Mul => BinOp::Mul,
                    hir::BinOp::Div => {
                        if signed {
                            BinOp::DivS
                        } else {
                            BinOp::DivU
                        }
                    }
                    hir::BinOp::Rem => {
                        if signed {
                            BinOp::RemS
                        } else {
                            BinOp::RemU
                        }
                    }
                    hir::BinOp::And => BinOp::And,
                    hir::BinOp::Or => BinOp::Or,
                    hir::BinOp::Xor => BinOp::Xor,
                    hir::BinOp::Shl => BinOp::Shl,
                    hir::BinOp::Shr => {
                        if signed {
                            BinOp::ShrS
                        } else {
                            BinOp::ShrU
                        }
                    }
                };
                let x = self.value(a);
                let mut y = self.value(b);
                if matches!(bop, BinOp::Shl | BinOp::ShrS | BinOp::ShrU) {
                    // The shift count may have another width; bring it to the
                    // left operand's width (counts are small).
                    let yt = self.types().size(b.ty);
                    let yit = self.ity(b.ty, loc);
                    if yt as u32 != it.size() {
                        y = self.conv(y, yit, it, false);
                    }
                }
                let d = self.vreg(it);
                self.f.signed[d.0 as usize] = signed;
                self.emit(Inst::Bin { op: bop, dst: d, a: x, b: y });
                Operand::Reg(d)
            }
            ExprKind::Unary(op, a) => {
                match op {
                    hir::UnOp::Not => {
                        // !x == (x == 0)
                        let at = a.ty;
                        let it = self.ity(at, loc);
                        let mut x = self.value(a);
                        if self.types().is_float(at) {
                            x = self.float_size(x);
                        }
                        let d = self.vreg(IrTy::I16);
                        self.emit(Inst::Cmp { cc: Cond::Eq, ty: it, dst: d, a: x, b: Operand::Imm(0) });
                        self.fit(Operand::Reg(d), IrTy::I16, ty, loc)
                    }
                    hir::UnOp::Neg if self.types().is_float(ty) => {
                        let x = self.value(a);
                        let d = self.vreg(IrTy::I32);
                        self.emit(Inst::Bin { op: BinOp::Xor, dst: d, a: x, b: Operand::Imm(0x8000_0000) });
                        Operand::Reg(d)
                    }
                    _ => {
                        let it = self.ity(ty, loc);
                        let x = self.value(a);
                        let d = self.vreg(it);
                        self.emit(Inst::Un { op: if *op == hir::UnOp::Neg { UnOp::Neg } else { UnOp::Not }, dst: d, a: x });
                        Operand::Reg(d)
                    }
                }
            }
            ExprKind::Cmp(op, a, b) => {
                let at = a.ty;
                let it = self.ity(at, loc);
                let signed = self.is_signed(at);
                let cc = cmp_cond(*op, signed);
                let x = self.value(a);
                let y = self.value(b);
                let (cc, it, x, y) = if self.types().is_float(at) {
                    let (cc, x, y) = self.float_cmp(*op, x, y);
                    (cc, IrTy::I16, x, y)
                } else {
                    (cc, it, x, y)
                };
                let d = self.vreg(IrTy::I16);
                self.emit(Inst::Cmp { cc, ty: it, dst: d, a: x, b: y });
                self.fit(Operand::Reg(d), IrTy::I16, ty, loc)
            }
            ExprKind::LogAnd(..) | ExprKind::LogOr(..) => {
                let it = self.ity(ty, loc);
                let d = self.vreg(it);
                let (bt, bf, end) = (self.new_block(), self.new_block(), self.new_block());
                self.cond_branch(e, bt, bf);
                self.cur = bt;
                self.emit(Inst::Mov { dst: d, src: Operand::Imm(1) });
                self.terminate(Term::Jmp(end));
                self.cur = bf;
                self.emit(Inst::Mov { dst: d, src: Operand::Imm(0) });
                self.terminate(Term::Jmp(end));
                self.cur = end;
                Operand::Reg(d)
            }
            ExprKind::Cond(c, a, b) => {
                let it = self.ity(ty, loc);
                let d = self.vreg(it);
                let (bt, bf, end) = (self.new_block(), self.new_block(), self.new_block());
                self.cond_branch(c, bt, bf);
                self.cur = bt;
                let x = self.value(a);
                self.emit(Inst::Mov { dst: d, src: x });
                self.terminate(Term::Jmp(end));
                self.cur = bf;
                let y = self.value(b);
                self.emit(Inst::Mov { dst: d, src: y });
                self.terminate(Term::Jmp(end));
                self.cur = end;
                Operand::Reg(d)
            }
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.value(b)
            }
            ExprKind::PtrAdd(..) => {
                let addr = self.ptr_addr(e);
                self.addr_value(addr)
            }
            ExprKind::PtrDiff(a, b, scale) => {
                let x = self.value(a);
                let y = self.value(b);
                let xl = self.conv(x, IrTy::Ptr, IrTy::I16, false);
                let yl = self.conv(y, IrTy::Ptr, IrTy::I16, false);
                let d = self.vreg(IrTy::I16);
                self.emit(Inst::Bin { op: BinOp::Sub, dst: d, a: xl, b: yl });
                if *scale == 1 {
                    return self.fit(Operand::Reg(d), IrTy::I16, ty, loc);
                }
                let q = self.vreg(IrTy::I16);
                self.emit(Inst::Bin { op: BinOp::DivS, dst: q, a: Operand::Reg(d), b: Operand::Imm(*scale as i64) });
                self.fit(Operand::Reg(q), IrTy::I16, ty, loc)
            }
            ExprKind::Cast(inner) => self.cast(inner, ty, loc),
            ExprKind::AddrOf(inner) => {
                if self.types().is_func(inner.ty) {
                    return self.func_addr(inner);
                }
                let lv = self.lvalue(inner);
                match lv {
                    LV::Mem(a, _, _) => self.addr_value(a),
                    LV::Reg(_) | LV::Bit(..) => {
                        self.error(loc, "cannot take this address");
                        Operand::Imm(0)
                    }
                }
            }
            ExprKind::Assign(lhs, rhs) => {
                if self.types().is_record(lhs.ty) {
                    self.agg_addr(e);
                    return Operand::Imm(0);
                }
                let v = self.value(rhs);
                let lv = self.lvalue(lhs);
                self.store(&lv, v.clone())
            }
            ExprKind::CompoundAssign(op, lhs, rhs, op_ty) => {
                let lv = self.lvalue(lhs);
                let lt = lhs.ty;
                let lit = self.ity(lt, loc);
                let oit = self.ity(*op_ty, loc);
                let cur = self.load(&lv);
                if self.types().is_float(*op_ty) {
                    let cur = self.cast_value(cur, lt, *op_ty, loc);
                    let y = self.value(rhs);
                    let v = self.float_binary(*op, cur, y, loc);
                    let back = self.cast_value(v, *op_ty, lt, loc);
                    return self.store(&lv, back);
                }
                let cur = self.conv(cur, lit, oit, self.is_signed(lt));
                let signed = self.is_signed(*op_ty);
                let bop = match op {
                    hir::BinOp::Add => BinOp::Add,
                    hir::BinOp::Sub => BinOp::Sub,
                    hir::BinOp::Mul => BinOp::Mul,
                    hir::BinOp::Div => {
                        if signed {
                            BinOp::DivS
                        } else {
                            BinOp::DivU
                        }
                    }
                    hir::BinOp::Rem => {
                        if signed {
                            BinOp::RemS
                        } else {
                            BinOp::RemU
                        }
                    }
                    hir::BinOp::And => BinOp::And,
                    hir::BinOp::Or => BinOp::Or,
                    hir::BinOp::Xor => BinOp::Xor,
                    hir::BinOp::Shl => BinOp::Shl,
                    hir::BinOp::Shr => {
                        if signed {
                            BinOp::ShrS
                        } else {
                            BinOp::ShrU
                        }
                    }
                };
                let mut y = self.value(rhs);
                if matches!(bop, BinOp::Shl | BinOp::ShrS | BinOp::ShrU) {
                    let yit = self.ity(rhs.ty, loc);
                    if yit != oit {
                        y = self.conv(y, yit, oit, false);
                    }
                }
                let d = self.vreg(oit);
                self.emit(Inst::Bin { op: bop, dst: d, a: cur, b: y });
                let back = self.conv(Operand::Reg(d), oit, lit, signed);
                self.store(&lv, back)
            }
            ExprKind::PtrCompoundAssign(lhs, rhs, scale, sub) => {
                let lv = self.lvalue(lhs);
                let cur = self.load(&lv);
                let rit = self.ity(rhs.ty, loc);
                let i = self.value(rhs);
                let i = self.conv(i, rit, IrTy::I16, true);
                let i = if *sub {
                    let n = self.vreg(IrTy::I16);
                    self.emit(Inst::Un { op: UnOp::Neg, dst: n, a: i });
                    Operand::Reg(n)
                } else {
                    i
                };
                let addr = self.index_addr(cur, i, *scale as u32);
                let v = self.addr_value(addr);
                self.store(&lv, v)
            }
            ExprKind::IncDec(lv, inc, prefix, step) => self.incdec(lv, *inc, *prefix, *step, loc),
            ExprKind::Call(..) => match self.call(e, None) {
                Some(o) => o,
                None => Operand::Imm(0),
            },
            ExprKind::StmtExpr(stmts, last) => {
                for s in stmts {
                    self.stmt(s);
                }
                match last {
                    Some(l) => self.value(l),
                    None => Operand::Imm(0),
                }
            }
            ExprKind::VaArg(_) => {
                let lv = self.lvalue(e);
                self.load(&lv)
            }
            ExprKind::ZeroInit(_) => Operand::Imm(0),
            _ => {
                self.error(loc, "unsupported expression");
                Operand::Imm(0)
            }
        }
    }

    /// Converts a value of IR type `from` to `to` (sign-extending when
    /// `signed`).
    fn conv(&mut self, v: Operand, from: IrTy, to: IrTy, signed: bool) -> Operand {
        if from == to {
            return v;
        }
        if let Operand::Imm(x) = v {
            let x = if signed { from.sext(x) } else { from.zext(x) };
            return Operand::Imm(to.zext(x));
        }
        let kind = if to.bits() < from.bits() {
            ConvKind::Trunc
        } else if signed {
            ConvKind::Sext
        } else {
            ConvKind::Zext
        };
        let d = self.vreg(to);
        self.emit(Inst::Conv { kind, dst: d, src: v, from });
        Operand::Reg(d)
    }

    /// Fits an I16 0/1 value to the expression's declared type.
    fn fit(&mut self, v: Operand, from: IrTy, ty: Ty, loc: Loc) -> Operand {
        let it = self.ity(ty, loc);
        self.conv(v, from, it, false)
    }

    fn cast(&mut self, inner: &hir::Expr, to: Ty, loc: Loc) -> Operand {
        let from = inner.ty;
        if self.types().is_void(to) {
            self.effect(inner);
            return Operand::Imm(0);
        }
        let v = self.value(inner);
        self.cast_value(v, from, to, loc)
    }

    fn cast_value(&mut self, v: Operand, from: Ty, to: Ty, loc: Loc) -> Operand {
        let fi = self.ity(from, loc);
        let ti = self.ity(to, loc);
        let v = if self.types().is_float(from) && matches!(self.types().kind(to), TyKind::Bool) { self.float_size(v) } else { v };
        if matches!(self.types().kind(to), TyKind::Bool) {
            if let Operand::Imm(x) = v {
                return Operand::Imm((fi.zext(x) != 0) as i64);
            }
            let d = self.vreg(IrTy::I16);
            self.emit(Inst::Cmp { cc: Cond::Ne, ty: fi, dst: d, a: v, b: Operand::Imm(0) });
            return self.conv(Operand::Reg(d), IrTy::I16, IrTy::I8, false);
        }
        match (self.types().is_float(from), self.types().is_float(to)) {
            (true, true) => return v,
            (true, false) => {
                let name = if ti == IrTy::I32 && !self.is_signed(to) { "lcc_ftou" } else { "lcc_ftoi" };
                let n = self.runtime(name, vec![v], IrTy::I32);
                return self.conv(n, IrTy::I32, ti, false);
            }
            (false, true) => {
                let signed = self.is_signed(from);
                let n = self.conv(v, fi, IrTy::I32, signed);
                return self.runtime(if signed { "lcc_itof" } else { "lcc_utof" }, vec![n], IrTy::I32);
            }
            _ => {}
        }
        match (fi, ti) {
            (IrTy::Ptr, IrTy::Ptr) => v,
            (_, IrTy::Ptr) => {
                // Integers become bank-0 addresses (hardware registers); a
                // 32-bit value keeps its bank byte.
                let signed = self.is_signed(from);
                if fi == IrTy::I8 {
                    let w = self.conv(v, IrTy::I8, IrTy::I16, signed);
                    return self.conv(w, IrTy::I16, IrTy::Ptr, false);
                }
                if fi == IrTy::I32 {
                    // Keep 24 bits.
                    if let Operand::Imm(x) = v {
                        return Operand::Imm(x & 0xff_ffff);
                    }
                    let d = self.vreg(IrTy::Ptr);
                    self.emit(Inst::Conv { kind: ConvKind::Trunc, dst: d, src: v, from: IrTy::I32 });
                    return Operand::Reg(d);
                }
                self.conv(v, fi, IrTy::Ptr, false)
            }
            (IrTy::Ptr, _) => self.conv(v, IrTy::Ptr, ti, false),
            _ => {
                let signed = self.is_signed(from);
                self.conv(v, fi, ti, signed)
            }
        }
    }

    fn func_addr(&mut self, f: &hir::Expr) -> Operand {
        match &f.kind {
            ExprKind::Global(g) => {
                let name = self.sym(*g);
                self.note_extern(*g);
                Operand::Global(name, 0)
            }
            ExprKind::Deref(p) => self.value(p),
            _ => {
                self.error(f.loc, "unsupported function designator");
                Operand::Imm(0)
            }
        }
    }

    fn note_extern(&mut self, g: GlobalId) {
        let gl = self.u.global(g);
        if !gl.is_func || gl.func.is_some() {
            return;
        }
        let name = self.sym(g);
        if self.externs.iter().any(|e| e.0 == name) {
            return;
        }
        let sig = self.types().sig(gl.ty).unwrap().clone();
        let params = sig
            .params
            .iter()
            .map(|p| match ir_ty(self.types(), *p) {
                Some(t) => ParamKind::Scalar(t),
                None => ParamKind::Aggregate(self.types().size(*p) as u32),
            })
            .collect();
        let ret = ir_ty(self.types(), sig.ret);
        self.externs.push((name, params, ret, sig.variadic || !sig.proto));
    }

    fn incdec(&mut self, lve: &hir::Expr, inc: bool, prefix: bool, step: u64, loc: Loc) -> Operand {
        let lv = self.lvalue(lve);
        let cur = self.load(&lv);
        let t = lve.ty;
        let it = self.ity(t, loc);
        // Materialise the old value for postfix use.
        let old = match &cur {
            Operand::Reg(r) if !prefix => {
                let o = self.vreg(it);
                self.emit(Inst::Mov { dst: o, src: Operand::Reg(*r) });
                Operand::Reg(o)
            }
            other => other.clone(),
        };
        let new = if it == IrTy::Ptr {
            let delta = if inc { step as i64 } else { -(step as i64) };
            let addr = match &cur {
                Operand::Reg(r) => Addr { base: Base::Reg(*r), offset: delta, index: None, place: Place::default() },
                Operand::Global(g, o) => Addr { base: Base::Global(g.clone()), offset: o + delta, index: None, place: Place::default() },
                Operand::Slot(s, o) => Addr { base: Base::Slot(*s), offset: o + delta, index: None, place: Place::default() },
                Operand::Imm(v) => Addr { base: Base::Abs(*v as u32), offset: delta, index: None, place: Place::default() },
            };
            self.addr_value(addr)
        } else if self.types().is_float(t) {
            let one = Operand::Imm((if inc { 1f32 } else { -1f32 }).to_bits() as i64);
            self.runtime("lcc_fadd", vec![cur, one], IrTy::I32)
        } else {
            let d = self.vreg(it);
            self.emit(Inst::Bin { op: if inc { BinOp::Add } else { BinOp::Sub }, dst: d, a: cur, b: Operand::Imm(1) });
            Operand::Reg(d)
        };
        let stored = self.store(&lv, new);
        if prefix {
            stored
        } else {
            old
        }
    }

    // ------------------------------------------------------------------ lvalues and addresses

    fn lvalue(&mut self, e: &hir::Expr) -> LV {
        let vol = self.types().is_volatile(e.ty);
        let mem_ty = |s: &mut Self, t: Ty| -> MemTy {
            match ir_ty(s.types(), t) {
                Some(it) => MemTy::Scalar(it),
                None => MemTy::Agg(s.types().size(t) as u32),
            }
        };
        match &e.kind {
            ExprKind::Local(l) => match self.home_of(*l) {
                Home::Reg(r) => LV::Reg(r),
                Home::Slot(s) => {
                    let mt = mem_ty(self, e.ty);
                    LV::Mem(Addr { base: Base::Slot(s), offset: 0, index: None, place: Place::default() }, mt, vol)
                }
                Home::Global(g) => {
                    let mt = mem_ty(self, e.ty);
                    LV::Mem(Addr { base: Base::Global(g), offset: 0, index: None, place: Place::default() }, mt, vol)
                }
            },
            ExprKind::Global(g) | ExprKind::Str(g) => {
                let name = self.sym(*g);
                let mt = mem_ty(self, e.ty);
                LV::Mem(Addr { base: Base::Global(name), offset: 0, index: None, place: Place::default() }, mt, vol)
            }
            ExprKind::Deref(p) => {
                let a = self.ptr_addr(p);
                let mt = mem_ty(self, e.ty);
                LV::Mem(a, mt, vol)
            }
            ExprKind::Member(obj, off) => {
                let mt = mem_ty(self, e.ty);
                match self.lvalue(obj) {
                    LV::Mem(mut a, _, v) => {
                        a.offset += *off as i64;
                        LV::Mem(a, mt, v || vol)
                    }
                    other => {
                        // A scalar local accessed as a struct cannot happen
                        // (records are never registers).
                        other
                    }
                }
            }
            ExprKind::BitField(obj, off, bit, width, unit, signed) => {
                let unit_ty = match unit {
                    1 => IrTy::I8,
                    2 => IrTy::I16,
                    _ => IrTy::I32,
                };
                if *unit > 4 || bit + width > unit_ty.bits() {
                    // A `long long` bit-field: 64-bit types are not supported.
                    self.error(e.loc, "bit-fields of 64-bit types are not supported by the 65816 backend");
                    return LV::Reg(self.vreg(IrTy::I16));
                }
                match self.lvalue(obj) {
                    LV::Mem(mut a, _, v) => {
                        a.offset += *off as i64;
                        LV::Bit(a, *bit, *width, unit_ty, *signed, v || vol)
                    }
                    other => other,
                }
            }
            ExprKind::CompoundLiteral(l, stmts) => {
                for s in stmts {
                    self.stmt(s);
                }
                let h = self.home_of(*l);
                let mt = mem_ty(self, e.ty);
                match h {
                    Home::Slot(s) => LV::Mem(Addr { base: Base::Slot(s), offset: 0, index: None, place: Place::default() }, mt, false),
                    Home::Reg(r) => LV::Reg(r),
                    Home::Global(g) => LV::Mem(Addr { base: Base::Global(g), offset: 0, index: None, place: Place::default() }, mt, false),
                }
            }
            _ => {
                // A non-lvalue aggregate (call result): into a temporary.
                // Only the kinds agg_addr handles itself: its fallback comes
                // back here.
                let agg_kind = matches!(e.kind, ExprKind::Call(..) | ExprKind::Assign(..) | ExprKind::Cond(..) | ExprKind::Comma(..) | ExprKind::StmtExpr(..));
                if self.types().is_record(e.ty) && agg_kind {
                    let a = self.agg_addr(e);
                    let n = self.types().size(e.ty) as u32;
                    return LV::Mem(a, MemTy::Agg(n), false);
                }
                if let ExprKind::VaArg(ap) = &e.kind {
                    // The arguments are on the stack in 816-tcc's layout, without
                    // gaps; none is narrower than an int.
                    let ap = self.lvalue(ap);
                    let list = self.load(&ap);
                    let at = self.vreg(IrTy::Ptr);
                    self.emit(Inst::Mov { dst: at, src: list });
                    let size = self.types().size(e.ty).max(2) as i64;
                    let next = self.addr_value(Addr { base: Base::Reg(at), offset: size, index: None, place: Place::default() });
                    self.store(&ap, next);
                    let mt = mem_ty(self, e.ty);
                    return LV::Mem(Addr { base: Base::Reg(at), offset: 0, index: None, place: Place::default() }, mt, false);
                }
                self.error(e.loc, "expression is not an lvalue");
                LV::Reg(self.vreg(IrTy::I16))
            }
        }
    }

    /// The address of an aggregate-valued expression.
    fn agg_addr(&mut self, e: &hir::Expr) -> Addr {
        match &e.kind {
            ExprKind::Call(..) => {
                let n = self.types().size(e.ty) as u32;
                let a = self.types().align(e.ty) as u32;
                let s = self.slot(n, a, "sret");
                let addr = Addr { base: Base::Slot(s), offset: 0, index: None, place: Place::default() };
                self.call(e, Some(addr.clone()));
                addr
            }
            ExprKind::Assign(lhs, rhs) => {
                let src = self.agg_addr(rhs);
                match self.lvalue(lhs) {
                    LV::Mem(dst, mt, _) => {
                        if let MemTy::Agg(size) = mt {
                            self.emit(Inst::Memcpy { dst: dst.clone(), src, size });
                        }
                        dst
                    }
                    _ => Addr { base: Base::Abs(0), offset: 0, index: None, place: Place::default() },
                }
            }
            ExprKind::Cond(c, a, b) => {
                let n = self.types().size(e.ty) as u32;
                let al = self.types().align(e.ty) as u32;
                let s = self.slot(n, al, "cond");
                let dst = Addr { base: Base::Slot(s), offset: 0, index: None, place: Place::default() };
                let (bt, bf, end) = (self.new_block(), self.new_block(), self.new_block());
                self.cond_branch(c, bt, bf);
                self.cur = bt;
                let x = self.agg_addr(a);
                self.emit(Inst::Memcpy { dst: dst.clone(), src: x, size: n });
                self.terminate(Term::Jmp(end));
                self.cur = bf;
                let y = self.agg_addr(b);
                self.emit(Inst::Memcpy { dst: dst.clone(), src: y, size: n });
                self.terminate(Term::Jmp(end));
                self.cur = end;
                dst
            }
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.agg_addr(b)
            }
            ExprKind::StmtExpr(stmts, last) => {
                for s in stmts {
                    self.stmt(s);
                }
                match last {
                    Some(l) => self.agg_addr(l),
                    None => Addr { base: Base::Abs(0), offset: 0, index: None, place: Place::default() },
                }
            }
            _ => match self.lvalue(e) {
                LV::Mem(a, _, _) => a,
                _ => {
                    self.error(e.loc, "unsupported aggregate expression");
                    Addr { base: Base::Abs(0), offset: 0, index: None, place: Place::default() }
                }
            },
        }
    }

    /// The address a pointer-valued expression points to, keeping global
    /// bases and scaled indexes structured.
    fn ptr_addr(&mut self, p: &hir::Expr) -> Addr {
        match &p.kind {
            ExprKind::AddrOf(inner) if !self.types().is_func(inner.ty) => match self.lvalue(inner) {
                LV::Mem(a, _, _) => a,
                _ => {
                    self.error(p.loc, "cannot take this address");
                    Addr { base: Base::Abs(0), offset: 0, index: None, place: Place::default() }
                }
            },
            ExprKind::PtrAdd(base, idx, scale) => {
                // Indexing an array from its start: a negative index would be
                // undefined, so the index may use the 65816's indexed modes
                // (which carry into the bank byte). Anything else with a
                // signed index may legally go backwards: compute the address
                // with 16-bit arithmetic, which wraps inside the bank.
                let array_start = matches!(&base.kind, ExprKind::AddrOf(inner) if self.types().is_array(inner.ty));
                let a = self.ptr_addr(base);
                let it = self.ity(idx.ty, idx.loc);
                let signed = self.is_signed(idx.ty);
                let i = self.value(idx);
                let i = self.conv(i, it, IrTy::I16, signed);
                if signed && !array_start && i.imm().is_none() {
                    let with = self.add_index(a, i, *scale as u32);
                    let v = self.addr_value(with);
                    return self.operand_addr(v);
                }
                self.add_index(a, i, *scale as u32)
            }
            ExprKind::Cast(inner) if self.types().is_ptr(inner.ty) => self.ptr_addr(inner),
            _ => {
                let v = self.value(p);
                self.operand_addr(v)
            }
        }
    }

    fn operand_addr(&mut self, v: Operand) -> Addr {
        match v {
            Operand::Reg(r) => Addr { base: Base::Reg(r), offset: 0, index: None, place: Place::default() },
            Operand::Global(g, o) => Addr { base: Base::Global(g), offset: o, index: None, place: Place::default() },
            Operand::Slot(s, o) => Addr { base: Base::Slot(s), offset: o, index: None, place: Place::default() },
            Operand::Imm(v) => Addr { base: Base::Abs((v as u32) & 0xff_ffff), offset: 0, index: None, place: Place::default() },
        }
    }

    /// `a + i*scale`, folding constants and keeping one scaled index.
    fn add_index(&mut self, mut a: Addr, i: Operand, scale: u32) -> Addr {
        match i {
            Operand::Imm(v) => {
                a.offset += (v as i16 as i64) * scale as i64;
                a
            }
            Operand::Reg(r) => {
                if a.index.is_some() {
                    // Materialise the first index.
                    let v = self.addr_value(a);
                    let mut b = self.operand_addr(v);
                    b.index = Some((r, scale));
                    return b;
                }
                a.index = Some((r, scale));
                a
            }
            other => {
                let v = self.addr_value(a);
                let r = self.vreg(IrTy::I16);
                let t = self.conv(other, IrTy::Ptr, IrTy::I16, false);
                self.emit(Inst::Mov { dst: r, src: t });
                let mut b = self.operand_addr(v);
                b.index = Some((r, scale));
                b
            }
        }
    }

    fn index_addr(&mut self, base: Operand, i: Operand, scale: u32) -> Addr {
        let a = self.operand_addr(base);
        self.add_index(a, i, scale)
    }

    /// A pointer value for an address.
    fn addr_value(&mut self, a: Addr) -> Operand {
        if a.index.is_none() {
            match &a.base {
                Base::Global(g) => return Operand::Global(g.clone(), a.offset),
                Base::Slot(s) => return Operand::Slot(*s, a.offset),
                Base::Reg(r) if a.offset == 0 => return Operand::Reg(*r),
                Base::Abs(x) => return Operand::Imm((*x as i64 & 0xff0000) | ((*x as i64 + a.offset) & 0xffff)),
                _ => {}
            }
        }
        let d = self.vreg(IrTy::Ptr);
        self.emit(Inst::Lea { dst: d, addr: a });
        Operand::Reg(d)
    }

    fn load(&mut self, lv: &LV) -> Operand {
        match lv {
            LV::Reg(r) => Operand::Reg(*r),
            LV::Mem(a, MemTy::Scalar(t), vol) => {
                let d = self.vreg(*t);
                self.emit(Inst::Load { dst: d, addr: a.clone(), volatile: *vol });
                Operand::Reg(d)
            }
            LV::Mem(_, MemTy::Agg(_), _) => {
                // Aggregates are handled by address; a scalar read of one is a
                // sema error.
                Operand::Imm(0)
            }
            LV::Bit(a, bit, width, ut, signed, vol) => {
                let w = self.vreg(*ut);
                self.emit(Inst::Load { dst: w, addr: a.clone(), volatile: *vol });
                // Extract: (w << (bits - bit - width)) >> (bits - width).
                let bits = ut.bits();
                let top = bits - bit - width;
                let mut v = Operand::Reg(w);
                if top > 0 {
                    let d = self.vreg(*ut);
                    self.emit(Inst::Bin { op: BinOp::Shl, dst: d, a: v, b: Operand::Imm(top as i64) });
                    v = Operand::Reg(d);
                }
                if bits - width > 0 {
                    let d = self.vreg(*ut);
                    self.emit(Inst::Bin { op: if *signed { BinOp::ShrS } else { BinOp::ShrU }, dst: d, a: v, b: Operand::Imm((bits - width) as i64) });
                    v = Operand::Reg(d);
                }
                v
            }
        }
    }

    /// Stores and returns the stored value (as the lvalue's type reads it).
    fn store(&mut self, lv: &LV, v: Operand) -> Operand {
        match lv {
            LV::Reg(r) => {
                self.emit(Inst::Mov { dst: *r, src: v });
                Operand::Reg(*r)
            }
            LV::Mem(a, MemTy::Scalar(t), vol) => {
                self.emit(Inst::Store { addr: a.clone(), src: v.clone(), ty: *t, volatile: *vol });
                v
            }
            LV::Mem(..) => v,
            LV::Bit(a, bit, width, ut, signed, vol) => {
                let old = self.vreg(*ut);
                self.emit(Inst::Load { dst: old, addr: a.clone(), volatile: *vol });
                let m = (((1u64 << width) - 1) << bit) as i64;
                let cleared = self.vreg(*ut);
                self.emit(Inst::Bin { op: BinOp::And, dst: cleared, a: Operand::Reg(old), b: Operand::Imm(ut.zext(!m)) });
                // The value arrives in the field's declared type, which is the
                // unit's; so does a constant, which has no type of its own.
                let vw = self.f.op_ty(&v, *ut);
                let vv = self.conv(v.clone(), vw, *ut, false);
                let sh = self.vreg(*ut);
                self.emit(Inst::Bin { op: BinOp::Shl, dst: sh, a: vv, b: Operand::Imm(*bit as i64) });
                let masked = self.vreg(*ut);
                self.emit(Inst::Bin { op: BinOp::And, dst: masked, a: Operand::Reg(sh), b: Operand::Imm(m) });
                let merged = self.vreg(*ut);
                self.emit(Inst::Bin { op: BinOp::Or, dst: merged, a: Operand::Reg(cleared), b: Operand::Reg(masked) });
                self.emit(Inst::Store { addr: a.clone(), src: Operand::Reg(merged), ty: *ut, volatile: *vol });
                // The expression's value is the field's new value (truncated
                // to the width).
                let tr = self.vreg(*ut);
                let bits = ut.bits();
                self.emit(Inst::Bin { op: BinOp::Shl, dst: tr, a: Operand::Reg(masked), b: Operand::Imm((bits - bit - width) as i64) });
                let r = self.vreg(*ut);
                self.emit(Inst::Bin {
                    op: if *signed { BinOp::ShrS } else { BinOp::ShrU },
                    dst: r,
                    a: Operand::Reg(tr),
                    b: Operand::Imm((bits - width) as i64),
                });
                self.conv(Operand::Reg(r), *ut, vw, *signed)
            }
        }
    }

    // ------------------------------------------------------------------ calls

    fn call(&mut self, e: &hir::Expr, sret: Option<Addr>) -> Option<Operand> {
        let ExprKind::Call(callee, args) = &e.kind else { unreachable!() };
        let fty = if self.types().is_func(callee.ty) { callee.ty } else { self.types().pointee(callee.ty).unwrap() };
        let sig = self.types().sig(fty).unwrap().clone();
        let mut ops = Vec::new();
        let mut arg_tys = Vec::new();
        let mut arg_kinds = Vec::new();
        for a in args {
            if self.types().is_record(a.ty) {
                let addr = self.agg_addr(a);
                let v = self.addr_value(addr);
                ops.push(v);
                arg_tys.push(IrTy::Ptr);
                arg_kinds.push(ParamKind::Aggregate(self.types().size(a.ty) as u32));
            } else {
                let it = self.ity(a.ty, a.loc);
                ops.push(self.value(a));
                arg_tys.push(it);
                arg_kinds.push(ParamKind::Scalar(it));
            }
        }
        let c = match &callee.kind {
            ExprKind::Global(g) if self.u.global(*g).is_func => {
                self.note_extern(*g);
                Callee::Direct(self.sym(*g))
            }
            _ => {
                let v = if self.types().is_func(callee.ty) { self.func_addr(callee) } else { self.value(callee) };
                Callee::Indirect(v)
            }
        };
        let ret = ir_ty(self.types(), sig.ret);
        let is_agg = self.types().is_record(sig.ret);
        let sret = if is_agg {
            Some(sret.unwrap_or_else(|| {
                let n = self.types().size(sig.ret) as u32;
                let s = self.slot(n, 2, "sret");
                Addr { base: Base::Slot(s), offset: 0, index: None, place: Place::default() }
            }))
        } else {
            None
        };
        let dst = ret.map(|t| self.vreg(t));
        self.emit(Inst::Call { dst, callee: c, args: ops, arg_tys, arg_kinds, sret, place: self.place });
        dst.map(Operand::Reg)
    }

    // ------------------------------------------------------------------ conditions

    fn cond_branch(&mut self, e: &hir::Expr, t: BlockId, f: BlockId) {
        self.at(e.loc);
        match &e.kind {
            ExprKind::IntConst(v) => {
                self.seal_to(if *v != 0 { t } else { f });
            }
            ExprKind::LogAnd(a, b) => {
                let mid = self.new_block();
                self.cond_branch(a, mid, f);
                self.cur = mid;
                self.cond_branch(b, t, f);
            }
            ExprKind::LogOr(a, b) => {
                let mid = self.new_block();
                self.cond_branch(a, t, mid);
                self.cur = mid;
                self.cond_branch(b, t, f);
            }
            ExprKind::Unary(hir::UnOp::Not, a) => self.cond_branch(a, f, t),
            ExprKind::Cmp(op, a, b) => {
                let at = a.ty;
                let it = self.ity(at, a.loc);
                let cc = cmp_cond(*op, self.is_signed(at));
                let x = self.value(a);
                let y = self.value(b);
                let (cc, it, x, y) = if self.types().is_float(at) {
                    let (cc, x, y) = self.float_cmp(*op, x, y);
                    (cc, IrTy::I16, x, y)
                } else {
                    (cc, it, x, y)
                };
                self.terminate(Term::BrCmp { cc, ty: it, a: x, b: y, t, f });
            }
            ExprKind::Cast(inner)
                if self.types().is_integer(e.ty) && self.types().is_integer(inner.ty) && self.types().size(e.ty) >= self.types().size(inner.ty) =>
            {
                // Widening does not change zero-ness.
                self.cond_branch(inner, t, f);
            }
            ExprKind::Comma(a, b) => {
                self.effect(a);
                self.cond_branch(b, t, f);
            }
            _ => {
                let it = self.ity(e.ty, e.loc);
                let mut v = self.value(e);
                if self.types().is_float(e.ty) {
                    v = self.float_size(v);
                }
                self.terminate(Term::BrCmp { cc: Cond::Ne, ty: it, a: v, b: Operand::Imm(0), t, f });
            }
        }
    }

    fn seal_to(&mut self, b: BlockId) {
        self.terminate(Term::Jmp(b));
    }
}

fn cmp_cond(op: hir::CmpOp, signed: bool) -> Cond {
    match (op, signed) {
        (hir::CmpOp::Eq, _) => Cond::Eq,
        (hir::CmpOp::Ne, _) => Cond::Ne,
        (hir::CmpOp::Lt, true) => Cond::LtS,
        (hir::CmpOp::Le, true) => Cond::LeS,
        (hir::CmpOp::Gt, true) => Cond::GtS,
        (hir::CmpOp::Ge, true) => Cond::GeS,
        (hir::CmpOp::Lt, false) => Cond::LtU,
        (hir::CmpOp::Le, false) => Cond::LeU,
        (hir::CmpOp::Gt, false) => Cond::GtU,
        (hir::CmpOp::Ge, false) => Cond::GeU,
    }
}
