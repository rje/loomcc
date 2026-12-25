//! Local arrays that are filled with constants and then only read are tables
//! in ROM: `const u8 step[] = {1, 2, 4};` in a function, or
//! `(u8[]){0, 2, 32, 34}[i]`, would otherwise be written to RAM again each
//! time.

use crate::copy::{dominates, dominators};
use loomcc_ir::*;
use std::collections::{BTreeSet, HashMap};

/// What a table holds, when all of it is known.
type Contents = (Vec<u8>, Vec<DataReloc>);

/// What a function does with one of its slots.
#[derive(Default)]
struct Uses {
    /// Writes of constants to constant places, and reads, as instructions.
    writes: Vec<(usize, usize)>,
    reads: Vec<(usize, usize)>,
    /// A read at a place only known at run time.
    indexed: bool,
    /// Anything else: written otherwise, or its address given away.
    other: bool,
}

/// The slots that a register may point into.
type Pointers = Vec<BTreeSet<u32>>;

fn slots_of(o: &Operand, p: &Pointers) -> BTreeSet<u32> {
    match o {
        Operand::Slot(s, _) => BTreeSet::from([s.0]),
        Operand::Reg(r) => p[r.0 as usize].clone(),
        _ => BTreeSet::new(),
    }
}

fn slots_at(a: &Addr, p: &Pointers) -> BTreeSet<u32> {
    match a.base {
        Base::Slot(s) => BTreeSet::from([s.0]),
        Base::Reg(r) => p[r.0 as usize].clone(),
        _ => BTreeSet::new(),
    }
}

/// A register that such an address is computed into, and from what.
fn derived(i: &Inst, p: &Pointers) -> Option<(VReg, BTreeSet<u32>)> {
    match i {
        Inst::Lea { dst, addr } => Some((*dst, slots_at(addr, p))),
        Inst::Mov { dst, src } => Some((*dst, slots_of(src, p))),
        Inst::Bin { op: BinOp::Add | BinOp::Sub, dst, a, b } => Some((*dst, &slots_of(a, p) | &slots_of(b, p))),
        _ => None,
    }
}

fn uses(f: &Func) -> Vec<Uses> {
    let mut p: Pointers = vec![BTreeSet::new(); f.vregs.len()];
    loop {
        let mut changed = false;
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            if let Some((d, from)) = derived(i, &p) {
                let d = &mut p[d.0 as usize];
                let before = d.len();
                d.extend(from);
                changed |= d.len() != before;
            }
        }
        if !changed {
            break;
        }
    }
    let mut out: Vec<Uses> = f.slots.iter().map(|_| Uses::default()).collect();
    // (What a struct argument is received into is no local array.)
    f.param_slots.iter().flatten().for_each(|s| out[s.0 as usize].other = true);
    // (Two arrays have two addresses, though two tables may share one.)
    let apart = |a: &Operand, b: &Operand, out: &mut Vec<Uses>| {
        let (a, b) = (slots_of(a, &p), slots_of(b, &p));
        if a != b && !a.is_empty() && !b.is_empty() {
            (&a | &b).into_iter().for_each(|s| out[s as usize].other = true);
        }
    };
    let whole = |a: &Addr| a.index.is_none() && matches!(a.base, Base::Slot(_));
    for (bi, b) in f.blocks.iter().enumerate() {
        for (k, i) in b.insts.iter().enumerate() {
            let at = (bi, k);
            let given = |o: &Operand, out: &mut Vec<Uses>| slots_of(o, &p).into_iter().for_each(|s| out[s as usize].other = true);
            let read = |a: &Addr, out: &mut Vec<Uses>| {
                for s in slots_at(a, &p) {
                    out[s as usize].reads.push(at);
                    out[s as usize].indexed |= !whole(a);
                }
            };
            let write = |a: &Addr, constant: bool, out: &mut Vec<Uses>| {
                for s in slots_at(a, &p) {
                    out[s as usize].writes.push(at);
                    out[s as usize].other |= !constant || !whole(a);
                }
            };
            match i {
                // (A near pointer is one to RAM.)
                Inst::Lea { dst, .. } | Inst::Mov { dst, .. } | Inst::Bin { op: BinOp::Add | BinOp::Sub, dst, .. } => {
                    if f.ty(*dst) != IrTy::Ptr {
                        let d = &p[dst.0 as usize];
                        d.iter().for_each(|&s| out[s as usize].other = true);
                    }
                }
                Inst::Cmp { a, b, .. } => apart(a, b, &mut out),
                Inst::Load { addr, volatile, .. } => {
                    read(addr, &mut out);
                    if *volatile {
                        slots_at(addr, &p).into_iter().for_each(|s| out[s as usize].other = true);
                    }
                }
                Inst::Store { addr, src, ty, volatile } => {
                    let constant = match src {
                        Operand::Imm(_) => true,
                        Operand::Global(..) => *ty == IrTy::Ptr,
                        _ => false,
                    };
                    write(addr, constant && !volatile, &mut out);
                    given(src, &mut out);
                }
                Inst::Memset { dst, .. } => write(dst, true, &mut out),
                Inst::Memcpy { dst, src, .. } => {
                    write(dst, matches!(&src.base, Base::Global(_)) && src.index.is_none(), &mut out);
                    read(src, &mut out);
                }
                Inst::Bin { a, b, .. } | Inst::MulWide { a, b, .. } | Inst::AddWord { a, b, .. } => {
                    given(a, &mut out);
                    given(b, &mut out);
                }
                Inst::Un { a, .. } | Inst::Conv { src: a, .. } => given(a, &mut out),
                Inst::Call { callee, args, sret, .. } => {
                    if let Callee::Indirect(o) = callee {
                        given(o, &mut out);
                    }
                    args.iter().for_each(|a| given(a, &mut out));
                    if let Some(a) = sret {
                        write(a, false, &mut out);
                    }
                }
            }
            // (An index is a number, whatever it was made from.)
            for a in i.addrs() {
                if let Some((r, _)) = a.index {
                    given(&Operand::Reg(r), &mut out);
                }
            }
        }
        if let Term::BrCmp { a, b, .. } = &b.term {
            apart(a, b, &mut out);
        } else {
            let gone = b.term.uses().into_iter().flat_map(|r| p[r.0 as usize].iter().copied()).collect::<Vec<_>>();
            gone.into_iter().for_each(|s| out[s as usize].other = true);
            if let Term::Ret(Some(Operand::Slot(s, _))) | Term::Br { cond: Operand::Slot(s, _), .. } | Term::Switch { val: Operand::Slot(s, _), .. } = &b.term {
                out[s.0 as usize].other = true;
            }
        }
    }
    out
}

/// What the writes leave in the slot.
fn contents(f: &Func, size: u32, writes: &[(usize, usize)], tables: &HashMap<String, Contents>) -> Option<Contents> {
    let mut bytes = vec![0u8; size as usize];
    let mut relocs: Vec<DataReloc> = vec![];
    for &(b, k) in writes {
        let (at, n) = match &f.blocks[b].insts[k] {
            Inst::Store { addr, ty, .. } => (addr.offset, ty.size()),
            Inst::Memset { dst, size, .. } | Inst::Memcpy { dst, size, .. } => (dst.offset, *size),
            _ => return None,
        };
        if at < 0 || at + n as i64 > size as i64 {
            return None;
        }
        let (at, to) = (at as u32, at as u32 + n);
        let there = &mut bytes[at as usize..to as usize];
        if relocs.iter().any(|r| r.offset < to && at < r.offset + r.width as u32 && !(at <= r.offset && r.offset + r.width as u32 <= to)) {
            return None;
        }
        relocs.retain(|r| r.offset < at || r.offset >= to);
        match &f.blocks[b].insts[k] {
            Inst::Store { src: Operand::Imm(v), .. } => there.copy_from_slice(&v.to_le_bytes()[..n as usize]),
            Inst::Store { src: Operand::Global(name, addend), .. } => {
                there.fill(0);
                relocs.push(DataReloc { offset: at, target: name.clone(), addend: *addend, width: n as u8 });
            }
            Inst::Memset { val, .. } => there.fill(*val),
            Inst::Memcpy { src: Addr { base: Base::Global(g), offset, .. }, .. } => {
                let (from, moved) = tables.get(g)?;
                let from_at = usize::try_from(*offset).ok()?;
                there.copy_from_slice(from.get(from_at..from_at + n as usize)?);
                for r in moved {
                    let (o, end) = (r.offset as i64 - offset, r.offset as i64 + r.width as i64 - offset);
                    if end <= 0 || o >= n as i64 {
                        continue;
                    }
                    if o < 0 || end > n as i64 {
                        return None;
                    }
                    relocs.push(DataReloc { offset: at + o as u32, ..r.clone() });
                }
            }
            _ => return None,
        }
    }
    relocs.sort_by_key(|r| r.offset);
    Some((bytes, relocs))
}

fn rename(f: &mut Func, slot: SlotId, name: &str) {
    let op = |o: &mut Operand| {
        if let Operand::Slot(s, n) = o {
            if *s == slot {
                *o = Operand::Global(name.to_string(), *n);
            }
        }
    };
    let at = |a: &mut Addr| {
        if a.base == Base::Slot(slot) {
            a.base = Base::Global(name.to_string());
        }
    };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            match i {
                Inst::Mov { src, .. } => op(src),
                Inst::Bin { a, b, .. } | Inst::Cmp { a, b, .. } => {
                    op(a);
                    op(b);
                }
                Inst::Lea { addr, .. } | Inst::Load { addr, .. } => at(addr),
                Inst::Memcpy { src, .. } => at(src),
                _ => {}
            }
        }
        if let Term::BrCmp { a, b, .. } = &mut b.term {
            op(a);
            op(b);
        }
    }
}

/// Puts such arrays in ROM.
pub fn constant_arrays(m: &mut Module) {
    let mut tables: HashMap<String, Contents> =
        m.globals.iter().filter(|g| g.section == Section::Rodata).filter_map(|g| Some((g.name.clone(), g.init.clone()?))).collect();
    // Those made here: the same contents are there once.
    let mut made: Vec<(String, Contents)> = vec![];
    for fi in 0..m.funcs.len() {
        let f = &m.funcs[fi];
        if f.slots.is_empty() {
            continue;
        }
        let mut idom = None;
        let mut found: Vec<(SlotId, Vec<(usize, usize)>, Contents)> = vec![];
        for (s, u) in uses(f).into_iter().enumerate() {
            let Some(&(block, last)) = u.writes.last() else { continue };
            // All written in one go, before anything reads it.
            if u.other || !u.indexed || u.writes[0].0 != block {
                continue;
            }
            let idom = idom.get_or_insert_with(|| dominators(f));
            if !u.reads.iter().all(|r| if r.0 == block { r.1 > last } else { dominates(idom, block, r.0) }) {
                continue;
            }
            if let Some(c) = contents(f, f.slots[s].size, &u.writes, &tables) {
                found.push((SlotId(s as u32), u.writes, c));
            }
        }
        let mut gone: Vec<(usize, usize)> = vec![];
        for (slot, writes, c) in found {
            let name = match made.iter().find(|t| t.1 == c) {
                Some(t) => t.0.clone(),
                None => {
                    let name = format!("{}t{}_{}", m.private, made.len(), m.funcs[fi].name);
                    m.globals.push(Global {
                        name: name.clone(),
                        size: c.0.len() as u32,
                        align: 1,
                        section: Section::Rodata,
                        exported: false,
                        init: Some(c.clone()),
                    });
                    tables.insert(name.clone(), c.clone());
                    made.push((name.clone(), c));
                    name
                }
            };
            rename(&mut m.funcs[fi], slot, &name);
            gone.extend(writes);
        }
        gone.sort();
        for (b, k) in gone.into_iter().rev() {
            m.funcs[fi].blocks[b].insts.remove(k);
        }
    }
}
