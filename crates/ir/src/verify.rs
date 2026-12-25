//! Checks on IR functions: every register, slot, block and symbol exists, and
//! operands have the types that instructions need. `unset_reads` finds
//! registers that may be read before they are set: C allows that for a local
//! variable, so it is no error, but no pass may bring one in.

use crate::ir::*;
use std::collections::HashSet;

/// What the operands of one instruction are checked against.
struct Checker<'a> {
    f: &'a Func,
    /// Functions and variables, when the module is known.
    symbols: Option<&'a HashSet<&'a str>>,
}

type Check = Result<(), String>;

fn err(m: impl Into<String>) -> Check {
    Err(m.into())
}

impl Checker<'_> {
    fn reg(&self, r: VReg) -> Check {
        match (r.0 as usize) < self.f.vregs.len() {
            true => Ok(()),
            false => err(format!("register %{} out of range", r.0)),
        }
    }

    fn symbol(&self, n: &str) -> Check {
        match self.symbols {
            Some(s) if !s.contains(n) => err(format!("unknown symbol '{n}'")),
            _ => Ok(()),
        }
    }

    fn slot(&self, s: SlotId) -> Check {
        match (s.0 as usize) < self.f.slots.len() {
            true => Ok(()),
            false => err(format!("slot {} out of range", s.0)),
        }
    }

    /// An operand of type `ty`.
    fn op(&self, o: &Operand, ty: IrTy) -> Check {
        match o {
            Operand::Imm(_) => return Ok(()),
            Operand::Reg(r) => self.reg(*r)?,
            Operand::Global(n, _) => self.symbol(n)?,
            Operand::Slot(s, _) => self.slot(*s)?,
        }
        // The low word of an address: a near pointer.
        if ty == IrTy::I16 && matches!(o, Operand::Global(..) | Operand::Slot(..)) {
            return Ok(());
        }
        let is = self.f.op_ty(o, ty);
        match is == ty {
            true => Ok(()),
            false => err(format!("operand {o} is {is}, not {ty}")),
        }
    }

    /// An operand of which only the low bits count: for a byte, a word does.
    fn low(&self, o: &Operand, ty: IrTy) -> Check {
        match o {
            Operand::Reg(r) if ty == IrTy::I8 && self.reg(*r).is_ok() && self.f.ty(*r) == IrTy::I16 => Ok(()),
            _ => self.op(o, ty),
        }
    }

    fn addr(&self, a: &Addr) -> Check {
        match &a.base {
            // (16 bits: a near pointer, into bank $7E.)
            Base::Reg(r) if self.reg(*r).is_ok() && self.f.ty(*r) == IrTy::I16 => {}
            Base::Reg(r) => self.op(&Operand::Reg(*r), IrTy::Ptr)?,
            Base::Global(n) => self.symbol(n)?,
            Base::Slot(s) => self.slot(*s)?,
            Base::Abs(_) => {}
        }
        match a.index {
            Some((_, 0)) => err("address index scaled by 0"),
            Some((r, _)) => self.op(&Operand::Reg(r), IrTy::I16),
            None => Ok(()),
        }
    }

    fn inst(&self, i: &Inst) -> Check {
        let ty = |r: &VReg| self.f.ty(*r);
        match i {
            Inst::Mov { dst, src } => self.op(src, ty(dst)),
            Inst::Bin { op, dst, a, b } => {
                if op.low_bits() {
                    self.low(a, ty(dst))?;
                } else {
                    self.op(a, ty(dst))?;
                }
                match op {
                    // The count has a type of its own.
                    BinOp::Shl | BinOp::ShrS | BinOp::ShrU => match b {
                        Operand::Reg(r) => self.reg(*r),
                        Operand::Imm(_) => Ok(()),
                        _ => err("shift by an address"),
                    },
                    _ if op.low_bits() => self.low(b, ty(dst)),
                    _ => self.op(b, ty(dst)),
                }
            }
            Inst::Un { dst, a, .. } => self.op(a, ty(dst)),
            Inst::AddWord { dst, a, b, .. } => {
                self.op(a, IrTy::I32)?;
                self.op(b, IrTy::I16)?;
                match ty(dst) {
                    IrTy::I32 => Ok(()),
                    t => err(format!("long sum in {t}")),
                }
            }
            Inst::MulWide { dst, a, b, .. } => {
                self.op(a, IrTy::I16)?;
                self.op(b, IrTy::I16)?;
                match ty(dst) {
                    IrTy::I16 | IrTy::I32 => Ok(()),
                    t => err(format!("whole product in {t}")),
                }
            }
            Inst::Cmp { ty: t, dst, a, b, .. } => {
                self.op(a, *t)?;
                self.op(b, *t)?;
                match ty(dst) {
                    IrTy::I16 => Ok(()),
                    t => err(format!("comparison result is {t}")),
                }
            }
            Inst::Conv { kind, dst, src, from } => {
                self.op(src, *from)?;
                let to = ty(dst);
                match kind {
                    ConvKind::Trunc if from.size() > to.size() || (*from, to) == (IrTy::I32, IrTy::Ptr) => Ok(()),
                    ConvKind::Sext | ConvKind::Zext if from.size() <= to.size() => Ok(()),
                    ConvKind::Part(1..=16) if (*from, to) == (IrTy::I32, IrTy::I16) => Ok(()),
                    ConvKind::Swap if (*from, to) == (IrTy::I16, IrTy::I16) => Ok(()),
                    ConvKind::Any if (*from, to) == (IrTy::I8, IrTy::I16) => Ok(()),
                    _ => err(format!("conversion from {from} to {to}")),
                }
            }
            Inst::Load { addr, .. } | Inst::Lea { addr, .. } => {
                self.addr(addr)?;
                match i {
                    Inst::Lea { dst, .. } if !matches!(ty(dst), IrTy::Ptr | IrTy::I16) => err("address in a register that is not a pointer"),
                    _ => Ok(()),
                }
            }
            Inst::Store { addr, src, ty, .. } => {
                self.addr(addr)?;
                self.low(src, *ty)
            }
            Inst::Call { callee, args, arg_tys, arg_kinds, sret, .. } => {
                match callee {
                    Callee::Direct(n) => self.symbol(n)?,
                    Callee::Indirect(o) => self.op(o, IrTy::Ptr)?,
                }
                if args.len() != arg_tys.len() || args.len() != arg_kinds.len() {
                    return err("arguments without types");
                }
                for (a, t) in args.iter().zip(arg_tys) {
                    self.op(a, *t)?;
                }
                sret.as_ref().map_or(Ok(()), |a| self.addr(a))
            }
            Inst::Memcpy { dst, src, .. } => {
                self.addr(dst)?;
                self.addr(src)
            }
            Inst::Memset { dst, .. } => self.addr(dst),
        }
    }

    fn term(&self, t: &Term) -> Check {
        if let Some(s) = t.succs().iter().find(|s| s.0 as usize >= self.f.blocks.len()) {
            return err(format!("branch to missing block b{}", s.0));
        }
        match t {
            Term::Br { cond: Operand::Reg(r), .. } => self.reg(*r),
            Term::BrCmp { ty, a, b, .. } => {
                self.op(a, *ty)?;
                self.op(b, *ty)
            }
            Term::Switch { val, ty, cases, .. } => {
                let mut seen = HashSet::new();
                if let Some((v, _)) = cases.iter().find(|(v, _)| !seen.insert(ty.zext(*v))) {
                    return err(format!("case {v} twice"));
                }
                self.op(val, *ty)
            }
            Term::Ret(Some(o)) => match self.f.ret {
                Some(t) => self.op(o, t),
                None => err("value returned from a function without one"),
            },
            _ => Ok(()),
        }
    }
}

fn verify(f: &Func, symbols: Option<&HashSet<&str>>) -> Check {
    let c = Checker { f, symbols };
    for (bi, b) in f.blocks.iter().enumerate() {
        for i in &b.insts {
            // Registers first: the rest, and printing, look up their types.
            i.uses().into_iter().chain(i.def()).try_for_each(|r| c.reg(r)).map_err(|e| format!("{} b{bi}: {e}", f.name))?;
            c.inst(i).map_err(|e| format!("{} b{bi}: {e} in `{}`", f.name, print_inst(f, i)))?;
        }
        c.term(&b.term).map_err(|e| format!("{} b{bi}: {e} in `{}`", f.name, print_term(&b.term)))?;
    }
    Ok(())
}

/// Checks one function (its symbols are taken as they are).
pub fn verify_func(f: &Func) -> Result<(), String> {
    verify(f, None)
}

pub fn verify_module(m: &Module) -> Result<(), String> {
    let names = m.globals.iter().map(|g| g.name.as_str()).chain(m.funcs.iter().map(|f| f.name.as_str()));
    let symbols: HashSet<&str> = names.chain(m.extern_funcs.iter().map(|e| e.0.as_str())).collect();
    m.funcs.iter().try_for_each(|f| verify(f, Some(&symbols)))
}

/// Registers that some path from the start reads before it sets them.
pub fn unset_reads(f: &Func) -> Vec<VReg> {
    reads_before(f, |a, b| a && b)
}

/// Registers that are read where no path from the start has set them.
pub fn never_set_reads(f: &Func) -> Vec<VReg> {
    reads_before(f, |a, b| a || b)
}

fn reads_before(f: &Func, meet: impl Fn(bool, bool) -> bool) -> Vec<VReg> {
    let n = f.vregs.len();
    let mut entry = vec![false; n];
    f.param_regs.iter().flatten().chain(&f.sret_reg).for_each(|r| entry[r.0 as usize] = true);
    // set[b]: set on every path to b found so far (None: no path yet).
    let mut set: Vec<Option<Vec<bool>>> = vec![None; f.blocks.len()];
    set[0] = Some(entry);
    let mut todo = vec![0];
    while let Some(b) = todo.pop() {
        let mut now = set[b].clone().unwrap();
        f.blocks[b].insts.iter().filter_map(|i| i.def()).for_each(|d| now[d.0 as usize] = true);
        for s in f.blocks[b].term.succs() {
            let into = &mut set[s.0 as usize];
            let met = match into {
                None => now.clone(),
                Some(old) => old.iter().zip(&now).map(|(a, b)| meet(*a, *b)).collect(),
            };
            if into.as_ref() != Some(&met) {
                *into = Some(met);
                todo.push(s.0 as usize);
            }
        }
    }
    let mut unset = vec![false; n];
    for (b, block) in f.blocks.iter().enumerate() {
        let Some(mut now) = set[b].take() else { continue };
        let mut read = |now: &[bool], uses: Vec<VReg>| uses.iter().filter(|u| !now[u.0 as usize]).for_each(|u| unset[u.0 as usize] = true);
        for i in &block.insts {
            read(&now, i.uses());
            if let Some(d) = i.def() {
                now[d.0 as usize] = true;
            }
        }
        read(&now, block.term.uses());
    }
    (0..n as u32).map(VReg).filter(|r| unset[r.0 as usize]).collect()
}
