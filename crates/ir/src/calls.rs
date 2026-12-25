//! Calls through another declaration than the function's own.
//!
//! Each file is compiled by its own declarations, and one may be missing or
//! wrong: `char *get();` here, `long get(int)` there. Once all files are
//! together, such a call gives its arguments the types that the function
//! expects, and takes the result as it is.

use crate::ir::*;
use std::collections::{BTreeMap, HashMap};

struct Shape {
    params: Vec<ParamKind>,
    variadic: bool,
    ret: Option<IrTy>,
}

fn conversion(from: IrTy, to: IrTy) -> ConvKind {
    if to.size() < from.size() {
        ConvKind::Trunc
    } else if to == IrTy::I32 && from != IrTy::Ptr {
        // What is passed without a declaration is an int.
        ConvKind::Sext
    } else {
        ConvKind::Zext
    }
}

/// Changes the calls that do not fit. Returns what to say about them: one
/// line for each function called so.
pub fn agree(m: &mut Module) -> Vec<String> {
    let shapes: HashMap<String, Shape> =
        m.funcs.iter().map(|f| (f.name.clone(), Shape { params: f.params.clone(), variadic: f.variadic, ret: f.ret })).collect();
    let mut said = BTreeMap::new();
    for f in &mut m.funcs {
        for bi in 0..f.blocks.len() {
            let mut out = Vec::with_capacity(f.blocks[bi].insts.len());
            for mut i in std::mem::take(&mut f.blocks[bi].insts) {
                let mut after = None;
                if let Inst::Call { dst, callee: Callee::Direct(n), args, arg_tys, arg_kinds, .. } = &mut i {
                    if let Some(s) = shapes.get(n.as_str()) {
                        let named = s.params.len() - s.variadic as usize;
                        for (k, p) in s.params[..named].iter().enumerate() {
                            let (Some(&from), ParamKind::Scalar(to)) = (arg_tys.get(k), *p) else { continue };
                            if from == to || !matches!(arg_kinds[k], ParamKind::Scalar(_)) {
                                continue;
                            }
                            // (What takes a char is given an int if it was declared
                            // without its arguments: `int f();`.)
                            let usual = (from, to) == (IrTy::I16, IrTy::I8);
                            if !usual {
                                said.entry(n.clone()).or_insert_with(|| {
                                    format!("a call in '{}' passes argument {} of '{n}' as {}, and '{n}' takes {}", f.name, k + 1, called(from), called(to))
                                });
                            }
                            let d = f.new_vreg(to);
                            out.push(Inst::Conv { kind: conversion(from, to), dst: d, src: args[k].clone(), from });
                            (args[k], arg_tys[k], arg_kinds[k]) = (Operand::Reg(d), to, *p);
                        }
                        if args.len() < named || !s.variadic && args.len() > named {
                            said.entry(n.clone())
                                .or_insert_with(|| format!("a call in '{}' passes {} arguments to '{n}', which takes {named}", f.name, args.len()));
                        }
                        if let Some(d) = *dst {
                            let from = f.ty(d);
                            if s.ret != Some(from) {
                                said.entry(n.clone()).or_insert_with(|| {
                                    let real = s.ret.map_or("nothing", called);
                                    format!("a call in '{}' takes the result of '{n}' to be {}, and '{n}' returns {real}", f.name, called(from))
                                });
                                after = Some(match s.ret {
                                    Some(t) => {
                                        let r = f.new_vreg(t);
                                        *dst = Some(r);
                                        Inst::Conv { kind: conversion(t, from), dst: d, src: Operand::Reg(r), from: t }
                                    }
                                    None => {
                                        *dst = None;
                                        Inst::Mov { dst: d, src: Operand::Imm(0) }
                                    }
                                });
                            }
                        }
                    }
                }
                out.push(i);
                out.extend(after);
            }
            f.blocks[bi].insts = out;
        }
    }
    said.into_values().map(|s| s + ": is the header that declares it included?").collect()
}

fn called(t: IrTy) -> &'static str {
    match t {
        IrTy::I8 => "a char",
        IrTy::I16 => "an int",
        IrTy::I32 => "a long",
        IrTy::Ptr => "a pointer",
    }
}
