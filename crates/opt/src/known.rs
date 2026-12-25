//! What a branch tells the code behind it: `if (a < b) ... else if (a > b)`
//! asks the second time only whether they differ, which takes one compare and
//! no look at the overflow.

use loomcc_ir::*;

/// How two values can stand to each other: less, equal, greater.
fn orders(cc: Cond) -> u8 {
    match cc {
        Cond::LtS | Cond::LtU => 1,
        Cond::Eq => 2,
        Cond::LeS | Cond::LeU => 3,
        Cond::GtS | Cond::GtU => 4,
        Cond::Ne => 5,
        Cond::GeS | Cond::GeU => 6,
    }
}

/// The values that `x cc k` allows, from the least to the most.
fn range(cc: Cond, ty: IrTy, k: i64, signed: bool) -> Option<(i64, i64)> {
    let half = ty.mask() as i64 / 2 + 1;
    let (low, high) = if signed { (-half, half - 1) } else { (0, ty.mask() as i64) };
    let k = if signed { ty.sext(k) } else { ty.zext(k) };
    let all = match orders(cc) {
        1 => (low, k - 1),
        2 => (k, k),
        3 => (low, k),
        4 => (k + 1, high),
        6 => (k, high),
        _ if k == low => (low + 1, high),
        _ if k == high => (low, high - 1),
        _ => return None,
    };
    (all.0 <= all.1).then_some(all)
}

enum Answer {
    Is(bool),
    /// The same as this comparison of the first operand.
    As(Cond, Operand),
}

/// The answer to `a cc b` where `fact` holds.
fn answer(fact: &(Cond, IrTy, Operand, Operand), cc: Cond, ty: IrTy, a: &Operand, b: &Operand) -> Option<Answer> {
    let (fc, ft, fa, fb) = fact;
    let sign = |c: Cond| !matches!(c, Cond::Eq | Cond::Ne);
    if *ft != ty || sign(*fc) && sign(cc) && fc.is_signed() != cc.is_signed() {
        return None;
    }
    let fc = if (fa, fb) == (a, b) {
        *fc
    } else if (fb, fa) == (a, b) {
        fc.swap()
    } else {
        // The same value and two constants.
        let (Operand::Reg(x), Operand::Reg(y), Some(k), Some(n)) = (fa, a, fb.imm(), b.imm()) else { return None };
        if x != y {
            return None;
        }
        let signed = if sign(*fc) { fc.is_signed() } else { cc.is_signed() };
        let had = range(*fc, ty, k, signed)?;
        if cc == Cond::Ne || cc == Cond::Eq {
            let n = if signed { ty.sext(n) } else { ty.zext(n) };
            return (n < had.0 || n > had.1 || had.0 == had.1).then_some(Answer::Is((had == (n, n)) == (cc == Cond::Eq)));
        }
        let asked = range(cc, ty, n, signed)?;
        let both = (had.0.max(asked.0), had.1.min(asked.1));
        let zero = |c| Some(Answer::As(c, Operand::Imm(0)));
        return match () {
            _ if both == had => Some(Answer::Is(true)),
            _ if both.0 > both.1 => Some(Answer::Is(false)),
            _ if both == (0, 0) => zero(Cond::Eq),
            _ if had.0 == 0 && both == (1, had.1) || had.1 == 0 && both == (had.0, -1) => zero(Cond::Ne),
            _ => None,
        };
    };
    let (had, asked) = (orders(fc), orders(cc));
    match had & asked {
        0 => Some(Answer::Is(false)),
        x if x == had => Some(Answer::Is(true)),
        2 if cc != Cond::Eq => Some(Answer::As(Cond::Eq, b.clone())),
        // (Of a sign there is nothing cheaper to ask.)
        _ if matches!(cc, Cond::LtS | Cond::GeS) && b.imm().is_some_and(|k| ty.zext(k) == 0) => None,
        x if x == had & 5 && had & 2 != 0 && cc != Cond::Ne => Some(Answer::As(Cond::Ne, b.clone())),
        _ => None,
    }
}

pub fn use_branches(f: &mut Func) -> bool {
    let preds = f.preds();
    let mut did = false;
    for b in 0..f.blocks.len() {
        // The branches on the only way here, the nearest first.
        let mut facts = vec![];
        let mut lost: Vec<VReg> = vec![];
        let mut at = b;
        for _ in 0..4 {
            let [p] = preds[at][..] else { break };
            let p = p.0 as usize;
            if p == b || at == 0 {
                break;
            }
            if let Term::BrCmp { cc, ty, a, b: with, t, f: e } = &f.blocks[p].term {
                let used = [a, with].into_iter().filter_map(|o| o.reg()).any(|r| lost.contains(&r));
                if t != e && !used && *ty != IrTy::Ptr {
                    facts.push((if t.0 as usize == at { *cc } else { cc.negate() }, *ty, a.clone(), with.clone()));
                }
            }
            lost.extend(f.blocks[p].insts.iter().filter_map(|i| i.def()));
            at = p;
        }
        if facts.is_empty() {
            continue;
        }
        let block = &mut f.blocks[b];
        for i in &mut block.insts {
            if let Inst::Cmp { cc, ty, dst, a, b: with } = i {
                let new = facts.iter().find_map(|x| answer(x, *cc, *ty, a, with));
                did |= new.is_some();
                match new {
                    Some(Answer::Is(v)) => *i = Inst::Mov { dst: *dst, src: Operand::Imm(v as i64) },
                    Some(Answer::As(c, o)) => (*cc, *with) = (c, o),
                    None => {}
                }
            }
            if let Some(d) = i.def() {
                facts.retain(|x| x.2.reg() != Some(d) && x.3.reg() != Some(d));
            }
        }
        if let Term::BrCmp { cc, ty, a, b: with, t, f: e } = &mut block.term {
            let new = facts.iter().find_map(|x| answer(x, *cc, *ty, a, with));
            did |= new.is_some();
            match new {
                Some(Answer::Is(v)) => block.term = Term::Jmp(if v { *t } else { *e }),
                Some(Answer::As(c, o)) => (*cc, *with) = (c, o),
                None => {}
            }
        }
    }
    did
}
