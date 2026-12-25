//! Longs of which only a word is wanted, and longs with a word that is known.
//!
//! The CPU works on 16 bits. `long` values that are taken apart and put
//! together (random numbers, checksums, colours, floating point) are pairs of
//! words, and what is done to one of them needs no look at the other.

use crate::bits::{Ones, Origin};
use loomcc_ir::*;

const LOW: u64 = 0xffff;

/// A word of a long: its own instruction, or a number.
fn word(f: &mut Func, ones: &Ones, o: &Operand, high: bool, before: &mut Vec<Inst>) -> Operand {
    let by = if high { 16 } else { 0 };
    if let Some(v) = o.imm() {
        return Operand::Imm(IrTy::I32.zext(v) >> by & LOW as i64);
    }
    if ones.operand(o, IrTy::I32) >> by & LOW == 0 {
        return Operand::Imm(0);
    }
    let dst = f.new_vreg(IrTy::I16);
    let kind = if high { ConvKind::Part(16) } else { ConvKind::Trunc };
    before.push(Inst::Conv { kind, dst, src: o.clone(), from: IrTy::I32 });
    Operand::Reg(dst)
}

/// Is this comparison of longs one of their high or low words?
fn compared(ones: &Ones, cc: Cond, ty: IrTy, a: &Operand, b: &Operand) -> Option<bool> {
    let known = |o: &Operand| matches!(o, Operand::Reg(_) | Operand::Imm(_));
    if ty != IrTy::I32 || !known(a) || !known(b) || a.imm().is_some() && b.imm().is_some() {
        return None;
    }
    let bits = ones.operand(a, ty) | ones.operand(b, ty);
    if bits >> 16 == 0 && !cc.is_signed() {
        return Some(false);
    }
    (bits & LOW == 0).then_some(true)
}

pub fn words_of_longs(f: &mut Func) -> bool {
    if !f.vregs.contains(&IrTy::I32) {
        return false;
    }
    let mut did = false;
    // (Once more for what the first round took from inside.)
    for _ in 0..4 {
        if !round(f) {
            break;
        }
        crate::dce::dce(f);
        did = true;
    }
    did
}

fn round(f: &mut Func) -> bool {
    let (ones, from) = (Ones::of(f), Origin::of(f));
    let mut whole = vec![false; f.vregs.len()];
    for b in &f.blocks {
        for i in &b.insts {
            if !matches!(i, Inst::Conv { kind: ConvKind::Trunc | ConvKind::Part(16), from: IrTy::I32, .. }) {
                i.uses().iter().for_each(|r| whole[r.0 as usize] = true);
            }
        }
        b.term.uses().iter().for_each(|r| whole[r.0 as usize] = true);
    }
    let mut found: Vec<(usize, usize, Vec<Inst>)> = vec![];
    for b in 0..f.blocks.len() {
        for k in 0..f.blocks[b].insts.len() {
            let mut new = vec![];
            match f.blocks[b].insts[k].clone() {
                Inst::Conv { kind: kind @ (ConvKind::Trunc | ConvKind::Part(16)), dst, src, from: IrTy::I32 } if f.ty(dst) == IrTy::I16 => {
                    let high = kind != ConvKind::Trunc;
                    let Some(Inst::Bin { op, dst: long, a, b: with }) = from.find(f, &src, (b, k)).cloned() else { continue };
                    let n = with.imm().map(|v| IrTy::I32.zext(v));
                    match (op, n) {
                        (BinOp::And | BinOp::Or | BinOp::Xor, _) if !whole[long.0 as usize] => {
                            let x = word(f, &ones, &a, high, &mut new);
                            let y = word(f, &ones, &with, high, &mut new);
                            new.push(Inst::Bin { op, dst, a: x, b: y });
                        }
                        (BinOp::Shl, Some(n @ 16..=31)) if high => {
                            let x = word(f, &ones, &a, false, &mut new);
                            new.push(Inst::Bin { op, dst, a: x, b: Operand::Imm(n - 16) });
                        }
                        (BinOp::ShrU, Some(n @ 17..=31)) if !high => {
                            let x = word(f, &ones, &a, true, &mut new);
                            new.push(Inst::Bin { op, dst, a: x, b: Operand::Imm(n - 16) });
                        }
                        (BinOp::Shl, Some(16..=31)) | (BinOp::ShrU, Some(16..=31)) if high == (op == BinOp::ShrU) => {
                            new.push(Inst::Mov { dst, src: Operand::Imm(0) });
                        }
                        _ => continue,
                    }
                }
                Inst::Cmp { cc, ty, dst, a, b: with } => {
                    let Some(high) = compared(&ones, cc, ty, &a, &with) else { continue };
                    let x = word(f, &ones, &a, high, &mut new);
                    let y = word(f, &ones, &with, high, &mut new);
                    new.push(Inst::Cmp { cc, ty: IrTy::I16, dst, a: x, b: y });
                }
                _ => continue,
            }
            found.push((b, k, new));
        }
        if let Term::BrCmp { cc, ty, a, b: with, t, f: no } = f.blocks[b].term.clone() {
            if let Some(high) = compared(&ones, cc, ty, &a, &with) {
                let mut new = vec![];
                let x = word(f, &ones, &a, high, &mut new);
                let y = word(f, &ones, &with, high, &mut new);
                f.blocks[b].term = Term::BrCmp { cc, ty: IrTy::I16, a: x, b: y, t, f: no };
                found.push((b, usize::MAX, new));
            }
        }
    }
    let did = !found.is_empty();
    for (b, k, new) in found.into_iter().rev() {
        let insts = &mut f.blocks[b].insts;
        if k == usize::MAX {
            insts.extend(new);
        } else {
            insts.splice(k..=k, new);
        }
    }
    did
}
