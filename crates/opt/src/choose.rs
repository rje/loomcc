//! `c ? 1 : 0` without branches: the carry that a comparison leaves is the
//! answer already.

use loomcc_ir::*;

/// The constant that a block gives to one register, if it does nothing else.
fn gives(f: &Func, b: BlockId, to: Option<BlockId>) -> Option<(VReg, i64, BlockId)> {
    let block = &f.blocks[b.0 as usize];
    match (&block.insts[..], &block.term) {
        ([Inst::Mov { dst, src: Operand::Imm(v) }], Term::Jmp(j)) if to.is_none_or(|t| t == *j) => Some((*dst, f.ty(*dst).zext(*v), *j)),
        _ => None,
    }
}

/// Makes a comparison of a choice between 0 and 1, 2, 4 or 8.
pub fn choose(f: &mut Func) -> bool {
    let preds = f.preds();
    let mut did = false;
    for b in 0..f.blocks.len() {
        let (cc, ty, x, y, t, e) = match &f.blocks[b].term {
            Term::BrCmp { cc, ty, a, b, t, f } => (*cc, *ty, a.clone(), b.clone(), *t, *f),
            Term::Br { cond: c @ Operand::Reg(r), t, f: e } => (Cond::Ne, f.ty(*r), c.clone(), Operand::Imm(0), *t, *e),
            _ => continue,
        };
        let only = |s: BlockId| preds[s.0 as usize].len() == 1 && s.0 as usize != b && s.0 != 0;
        // What the register holds before the branch, for a choice of whether
        // to change it.
        let before = |f: &Func, d: VReg| -> Option<(usize, i64)> {
            let read = |o: &Operand| *o == Operand::Reg(d);
            if read(&x) || read(&y) {
                return None;
            }
            for (k, i) in f.blocks[b].insts.iter().enumerate().rev() {
                match i {
                    Inst::Mov { dst, src: Operand::Imm(v) } if *dst == d => return Some((k, f.ty(d).zext(*v))),
                    _ if i.def() == Some(d) || i.uses().contains(&d) => return None,
                    _ => {}
                }
            }
            None
        };
        // (Register, its value if the condition holds and if not, the block
        // after, an instruction that is no longer needed.)
        let found = if only(t) && only(e) {
            gives(f, t, None).and_then(|(d, v, j)| gives(f, e, Some(j)).filter(|g| g.0 == d).map(|g| (d, v, g.1, j, None)))
        } else if only(t) {
            gives(f, t, Some(e)).and_then(|(d, v, j)| before(f, d).map(|(k, w)| (d, v, w, j, Some(k))))
        } else if only(e) {
            gives(f, e, Some(t)).and_then(|(d, w, j)| before(f, d).map(|(k, v)| (d, v, w, j, Some(k))))
        } else {
            None
        };
        let Some((d, yes, no, after, old)) = found else { continue };
        let (cc, big) = match (yes, no) {
            (v @ (1 | 2 | 4 | 8), 0) => (cc, v),
            (0, v @ (1 | 2 | 4 | 8)) => (cc.negate(), v),
            _ => continue,
        };
        if f.ty(d) == IrTy::Ptr || ty == IrTy::Ptr {
            continue;
        }
        let mut new = vec![];
        let mut r = f.new_vreg(IrTy::I16);
        new.push(Inst::Cmp { cc, ty, dst: r, a: x.clone(), b: y.clone() });
        if big > 1 {
            let s = f.new_vreg(IrTy::I16);
            new.push(Inst::Bin { op: BinOp::Shl, dst: s, a: Operand::Reg(r), b: Operand::Imm(big.trailing_zeros() as i64) });
            r = s;
        }
        let src = Operand::Reg(r);
        new.push(match f.ty(d) {
            IrTy::I8 => Inst::Conv { kind: ConvKind::Trunc, dst: d, src, from: IrTy::I16 },
            IrTy::I32 => Inst::Conv { kind: ConvKind::Zext, dst: d, src, from: IrTy::I16 },
            _ => Inst::Mov { dst: d, src },
        });
        let block = &mut f.blocks[b];
        if let Some(k) = old {
            block.insts.remove(k);
        }
        block.insts.extend(new);
        block.term = Term::Jmp(after);
        did = true;
        // (The blocks before each block stay the same but for these, which
        // nothing reaches now.)
    }
    did
}
