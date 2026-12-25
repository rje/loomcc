//! loomcc-w65816: the 65816 backend. Emits WLA-DX assembly that links beside
//! 816-tcc objects: every externally visible function has an 816-tcc ABI
//! entry under its C name; internal calls pass arguments straight into the
//! callee's static frame and return in A (A:X for 32-bit values).

pub mod alloc;
pub mod analysis;
mod arith;
mod around;
pub mod asm;
mod bounds;
mod copies;
pub mod dynframe;
pub mod isel;
mod tidy;

use alloc::{Alloc, DP_POOL};
use asm::{print_line, relax_branches, Line, Mode};
use isel::{Gen, Helper};
use loomcc_ir::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

#[derive(Clone, Debug)]
pub struct FuncInfo {
    pub frame_sym: String,
    pub body_label: String,
    pub params: Vec<ParamKind>,
    pub variadic: bool,
    pub param_offsets: Vec<u32>,
    pub sret_offset: Option<u32>,
    pub ret: Option<IrTy>,
    pub has_abi_entry: bool,
    /// Where each scalar parameter lives in the callee (callers write it
    /// there); None for aggregates (their frame slot).
    pub param_homes: Vec<Option<alloc::Home>>,
    pub sret_home: Option<alloc::Home>,
    /// A frame on the hardware stack (recursive functions; see dynframe):
    /// its size in bytes, direct-page register file included. Callers push
    /// the arguments in the 816-tcc layout and jump to the body label.
    pub dyn_frame: Option<u32>,
    /// Its slots may be beyond direct-page reach: slot accesses use X.
    pub dyn_slot_x: bool,
    /// Offset of the frame above D (past the register file).
    pub dyn_base: u32,
}

pub struct ModuleInfo {
    pub funcs: HashMap<String, FuncInfo>,
    /// Globals known to live in bank $7E (16-bit absolute addressing works
    /// with DBR = $7E).
    pub near_globals: HashSet<String>,
    pub tag: String,
    /// cstack offset of each function's frame.
    pub frame_base: HashMap<String, u32>,
    /// Parameter kinds of functions outside the module (816-tcc ABI calls).
    pub externs: HashMap<String, Vec<ParamKind>>,
    /// Functions reachable from an interrupt root.
    pub interrupt_funcs: HashSet<String>,
    /// Recursive call-graph components: function -> component index.
    pub scc_of: HashMap<String, usize>,
    /// Members of each recursive component with their frame sizes.
    pub scc_members: Vec<Vec<(String, u32)>>,
    /// The program's entry function clears the module's zero-initialised
    /// variables: its name, their first symbol and their size (even).
    pub clear_bss: Option<(String, String, u32)>,
    /// Functions whose 816-tcc entry looks which context calls it.
    pub nmi_entries: HashSet<String>,
    /// What functions take in registers and direct page (tidy).
    pub taken: HashMap<String, tidy::Set>,
    /// Speed before size: short helpers in line.
    pub in_line: bool,
}

impl ModuleInfo {
    /// The function has a frame on the hardware stack (D points at it).
    pub fn is_dyn(&self, f: &str) -> bool {
        self.funcs.get(f).is_some_and(|i| i.dyn_frame.is_some())
    }
}

/// The function can be called through the 816-tcc ABI.
fn has_abi_entry(f: &Func) -> bool {
    f.exported || f.address_taken || f.variadic || f.name == "main"
}

/// The direct-page words a function with an 816-tcc entry writes its result
/// to (isel, `Term::Ret`). Internal callers read the result from A, but the
/// words change under them all the same.
fn abi_result_words(f: &Func) -> &'static [u8] {
    match f.ret {
        Some(_) if !has_abi_entry(f) => &[],
        None => &[],
        Some(IrTy::I32) => &[0x00, 0x04],
        Some(IrTy::Ptr) => &[0x00, 0x02],
        Some(_) => &[0x00],
    }
}

/// Functions reachable from an interrupt root through direct calls (calls
/// through pointers were resolved to copies by `clone_for_interrupts`).
fn interrupt_reach(m: &Module) -> HashSet<String> {
    let index: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let mut out = HashSet::new();
    let mut stack: Vec<usize> = m.funcs.iter().enumerate().filter(|(_, f)| f.interrupt).map(|(i, _)| i).collect();
    while let Some(v) = stack.pop() {
        if out.insert(m.funcs[v].name.clone()) {
            for b in &m.funcs[v].blocks {
                for i in &b.insts {
                    if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                        if let Some(&j) = index.get(n.as_str()) {
                            stack.push(j);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Strongly connected components of the direct call graph that contain a
/// cycle (recursion).
fn recursive_components(m: &Module, callbacks: &Callbacks) -> Vec<Vec<usize>> {
    let n = m.funcs.len();
    let index: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let succ: Vec<Vec<usize>> = m
        .funcs
        .iter()
        .map(|f| {
            let mut v = Vec::new();
            for b in &f.blocks {
                for i in &b.insts {
                    match i {
                        Inst::Call { callee: Callee::Direct(c), .. } => match index.get(c.as_str()) {
                            Some(&j) => v.push(j),
                            // Code outside the module may call back.
                            None => v.extend(callbacks.targets(m, f, c)),
                        },
                        // In interrupt code only foreign targets are left
                        // (clone_for_interrupts).
                        Inst::Call { callee: Callee::Indirect(_), .. } if f.interrupt => {}
                        Inst::Call { callee: Callee::Indirect(_), .. } => {
                            v.extend(m.funcs.iter().enumerate().filter(|(_, g)| g.address_taken).map(|(j, _)| j));
                        }
                        _ => {}
                    }
                }
            }
            v
        })
        .collect();
    // Tarjan.
    struct St {
        idx: Vec<Option<usize>>,
        low: Vec<usize>,
        on: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    fn go(v: usize, succ: &[Vec<usize>], st: &mut St) {
        st.idx[v] = Some(st.next);
        st.low[v] = st.next;
        st.next += 1;
        st.stack.push(v);
        st.on[v] = true;
        for &w in &succ[v] {
            match st.idx[w] {
                None => {
                    go(w, succ, st);
                    st.low[v] = st.low[v].min(st.low[w]);
                }
                Some(i) if st.on[w] => st.low[v] = st.low[v].min(i),
                _ => {}
            }
        }
        if Some(st.low[v]) == st.idx[v] {
            let mut comp = Vec::new();
            loop {
                let w = st.stack.pop().unwrap();
                st.on[w] = false;
                comp.push(w);
                if w == v {
                    break;
                }
            }
            let cyclic = comp.len() > 1 || succ[v].contains(&v);
            if cyclic {
                st.out.push(comp);
            }
        }
    }
    let mut st = St { idx: vec![None; n], low: vec![0; n], on: vec![false; n], stack: Vec::new(), next: 0, out: Vec::new() };
    for v in 0..n {
        if st.idx[v].is_none() {
            go(v, &succ, &mut st);
        }
    }
    st.out
}

impl ModuleInfo {
    pub fn frame_symbol(&self, f: &str) -> String {
        format!("lcf_{}", f)
    }

    /// Four bytes of the 32-bit helpers, where a division leaves the remainder.
    pub fn work_ram(&self, irq: bool) -> String {
        format!("lcc_h32{}_{}", if irq { "i" } else { "" }, self.tag)
    }

    pub fn helper_name(&self, h: Helper) -> String {
        let base = match h {
            Helper::Mul16 => "mul16",
            Helper::MulWordByte => "mulwb",
            Helper::MulU32 => "mulu",
            Helper::MulS32 => "muls",
            Helper::MulWideByte(false) => "mulub",
            Helper::MulWideByte(true) => "mulsb",
            Helper::MulMiddle(false, false) => "mulum",
            Helper::MulMiddle(true, false) => "mulsm",
            Helper::MulMiddle(false, true) => "mulumb",
            Helper::MulMiddle(true, true) => "mulsmb",
            Helper::DivU16 => "divu16",
            Helper::DivS16 => "divs16",
            Helper::JslR10 => "jslr10",
            Helper::Mul16Soft => "mul16s",
            Helper::DivU16Soft => "divu16s",
            Helper::DivS16Soft => "divs16s",
            Helper::A32(c, irq) => {
                let n = ["mul32", "divu32", "divs32", "remu32", "rems32"][c as usize];
                return format!("lcc_{}{}_{}", n, if irq { "i" } else { "" }, self.tag);
            }
        };
        format!("lcc_{}_{}", base, self.tag)
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    /// ROM code bank base (`$80` for LoROM FastROM).
    pub rom_base: u32,
    /// Unit tag for private labels (the output file stem).
    pub tag: String,
    /// The functions that code outside the module calls back.
    pub callbacks: Callbacks,
    /// Bytes of hardware stack the program may use (Loom reserves 7,632);
    /// recursion is reported against it.
    pub stack_budget: u32,
    /// The function the startup code calls. PVSnesLib's crt0 clears no more
    /// than one object's `.bss`, so this function's 816-tcc entry clears
    /// this module's before anything else (F46).
    pub entry: String,
    /// Copy short blocks to where a jump to them is.
    pub copies: bool,
}

/// Warnings about assembly between C that reads or writes a variable with a
/// 16-bit address though it is not in the bank that those go to.
fn out_of_reach(m: &Module, text: &str) -> Vec<String> {
    let near: HashSet<&str> = m.near_globals().map(|g| g.name.as_str()).collect();
    let far = |l: &str| {
        let mut words = l.split(';').next()?.split_whitespace().skip_while(|w| w.ends_with(':'));
        let (op, at) = (words.next()?, words.next()?);
        let name = at.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next()?;
        let global = m.global(name).filter(|_| !near.contains(name))?;
        let long = op.ends_with(".l") || at.contains(".l") || op.starts_with(['j', 'J', '.', 'p', 'P', 'b', 'B']) && !op.starts_with("bi");
        // (Only a definition says where it is.)
        let place = match global.section {
            _ if long || global.init.is_none() => return None,
            Section::Rodata => "in ROM",
            _ => "in bank $7F, as it has an initial value",
        };
        let c = c_name(name);
        Some(format!("assembly: '{op} {c}' reaches bank $7E only, and '{c}' is {place}: use '{}.l'", op.split('.').next()?))
    };
    text.lines().filter_map(far).collect()
}

/// Which functions code outside the module (hand assembly, PVSnesLib) may
/// call while one of our functions is active.
#[derive(Clone, Debug, Default)]
pub enum Callbacks {
    /// Nothing is known: any exported or address-taken function.
    #[default]
    Unknown,
    /// Exactly these.
    Named(HashSet<String>),
    /// All names in the program's assembly files. Those files may call the
    /// functions they name; they and libraries may call what a pointer names.
    Assembly(HashSet<String>),
}

/// The name of an interrupt's own copy of a function.
const NMI_COPY: &str = "__nmi";

impl Callbacks {
    /// Whether a call of the external function `callee` (None: through a
    /// pointer) may call `f` back, `f` being no interrupt's copy.
    fn calls_back(&self, callee: Option<&str>, f: &Func) -> bool {
        if callee.is_some_and(|c| !may_call_back(c)) {
            return false;
        }
        match self {
            Callbacks::Unknown => f.exported || f.address_taken,
            Callbacks::Named(names) => names.contains(&f.name),
            // A handler's address is taken for nmiSet; nothing else calls it.
            Callbacks::Assembly(names) => f.address_taken && !f.interrupt || callee.is_none_or(|c| names.contains(c)) && names.contains(&f.name),
        }
    }

    /// The functions `caller` may get called back by calling `callee`. In an
    /// interrupt these are the copies `clone_for_interrupts` made.
    fn targets(&self, m: &Module, caller: &Func, callee: &str) -> Vec<usize> {
        let copies = caller.interrupt && !matches!(self, Callbacks::Unknown);
        let called = |g: &Func| match g.name.strip_suffix(NMI_COPY).filter(|_| g.interrupt) {
            Some(name) => copies && self.calls_back(Some(callee), &Func { name: name.into(), interrupt: false, ..Func::clone(g) }),
            None => !copies && self.calls_back(Some(callee), g),
        };
        (0..m.funcs.len()).filter(|&j| called(&m.funcs[j])).collect()
    }
}

impl Default for Options {
    fn default() -> Options {
        Options { rom_base: 0x80, tag: "unit".into(), callbacks: Callbacks::Unknown, stack_budget: 7632, entry: "main".into(), copies: true }
    }
}

pub struct Output {
    pub asm: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// Functions whose code is larger than a ROM bank (name, bytes): they
    /// cannot link. The driver retries without inlining into them.
    pub oversized: Vec<(String, u32)>,
    /// Bytes of compiled stack (static frames) this module reserves.
    pub cstack_bytes: u32,
    pub sizes: Sizes,
}

/// What takes how many bytes: names and sizes.
#[derive(Default)]
pub struct Sizes {
    pub code: Vec<(String, u32)>,
    pub constants: Vec<(String, u32)>,
    /// Variables that start with a value, which is in ROM too, and the others.
    pub initialised: Vec<(String, u32)>,
    pub zeroed: Vec<(String, u32)>,
}

impl Sizes {
    /// A text for people, largest first. `cstack`: bytes of static frames.
    pub fn report(&self, cstack: u32) -> String {
        let sum = |v: &[(String, u32)]| v.iter().map(|x| x.1).sum::<u32>();
        let (code, constants) = (sum(&self.code), sum(&self.constants));
        let (initialised, zeroed) = (sum(&self.initialised), sum(&self.zeroed));
        let mut out = format!(
            "ROM: {:6} bytes: code {code}, constants {constants}, first values of variables {initialised}\nRAM: {:6} bytes: variables {}, locals and arguments {cstack}\n(Of this program's C, without the library and assembly.)\n",
            code + constants + initialised,
            initialised + zeroed + cstack,
            initialised + zeroed,
        );
        let variables: Vec<_> = self.initialised.iter().chain(&self.zeroed).cloned().collect();
        for (title, list) in [("code", &self.code), ("constants", &self.constants), ("variables", &variables)] {
            let mut list: Vec<_> = list.iter().filter(|x| x.1 > 0).collect();
            list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            if !list.is_empty() {
                let _ = writeln!(out, "\n bytes  {title}");
            }
            for (name, bytes) in list {
                let _ = writeln!(out, "{bytes:6}  {name}");
            }
        }
        out
    }
}

/// A LoROM bank: the most code one function (one SUPERFREE section) can hold.
pub const BANK_BYTES: u32 = 0x8000;
/// Constants are put in sections of about this size.
const RODATA_SECTION: u32 = 2048;

/// Generates a function's code; then again, asking the ways into its loops to
/// bring what the loop loads first, for as long as that makes it faster.
fn generate<'a>(f: &'a Func, a: &'a Alloc, mi: &'a ModuleInfo, prefix: String, abi_entry: bool, volatile: &HashSet<String>, fast: bool) -> Gen<'a> {
    let weights = analysis::frequency(f);
    let around = std::rc::Rc::new(isel::Around::of(f, a));
    let frame = tidy::Frame::of(f, &a.homes, mi.frame_symbol(&f.name));
    let run = |by: isel::Order, entries: isel::Entries| {
        let mut g = Gen::new(f, a, mi, &around, prefix.clone());
        (g.by, g.entries) = (by, entries);
        g.gen_function(abi_entry);
        let mut lines = g.lines.clone();
        peephole(&mut lines, volatile);
        tidy::tidy(&mut lines, volatile, tidy::Outside { results: tidy::results(f, abi_entry), taken: &mi.taken, frame: &frame });
        relax_branches(&mut lines, &mut 0);
        let cost = if fast { clocks(&lines, &format!("__{prefix}b"), &weights) } else { code_bytes(&lines) as u64 };
        (g, cost)
    };
    let (mut best, mut cost) = run(Default::default(), Default::default());
    for by in isel::Order::ALL.into_iter().skip(1) {
        let (g, c) = run(by, Default::default());
        if c < cost {
            (best, cost) = (g, c);
        }
    }
    let mut heads: Vec<usize> = best.first.keys().copied().collect();
    heads.sort_by_key(|&b| std::cmp::Reverse(weights[b]));
    // Each trial writes the whole function again, so a long one gets only its
    // busiest loops tried.
    let mut lines_left = 600_000usize;
    for b in heads {
        if lines_left == 0 {
            break;
        }
        let Some(&all) = best.first.get(&b) else { continue };
        // (Each alone, each pair, all.)
        let some = |set: usize| -> [Option<VReg>; 3] { std::array::from_fn(|j| all[j].filter(|_| set >> j & 1 != 0)) };
        let mut ways: Vec<_> = (1..8).map(some).filter(|w| w.iter().any(|r| r.is_some())).collect();
        ways.sort();
        ways.dedup();
        let before = best.entries.clone();
        for way in ways {
            let mut entries = before.clone();
            entries.insert(b, way);
            let (g, c) = run(best.by, entries);
            lines_left = lines_left.saturating_sub(g.lines.len());
            if !g.broken && g.errors.is_empty() && c < cost {
                (best, cost) = (g, c);
            }
        }
    }
    best
}

/// About how many clocks a function's lines take, each block (`label` and its
/// number) as often as `weights` says.
fn clocks(lines: &[Line], label: &str, weights: &[u32]) -> u64 {
    let (mut sum, mut weight, mut wide) = (0u64, 1u64, true);
    for l in lines {
        match l {
            Line::Label(n) => {
                if let Some(w) = n.strip_prefix(label).and_then(|b| b.parse::<usize>().ok()).and_then(|b| weights.get(b)) {
                    weight = *w as u64;
                }
                wide = true;
            }
            Line::Inst { mnem, mode, wide_imm, .. } => {
                match *mnem {
                    "sep" => wide = false,
                    "rep" => wide = true,
                    _ => {}
                }
                sum += weight * asm::clocks(mnem, mode, *wide_imm, wide) as u64;
            }
            _ => {}
        }
    }
    sum
}

fn code_bytes(lines: &[Line]) -> u32 {
    lines
        .iter()
        .map(|l| match l {
            Line::Inst { mnem, mode, wide_imm, .. } => asm::size(mnem, mode, *wide_imm),
            Line::Data(_, n) => *n,
            _ => 0,
        })
        .sum()
}

fn is_transfer(l: &Line) -> bool {
    matches!(l, Line::Inst { mnem: "bra" | "brl" | "jml" | "jmp" | "rtl" | "rts" | "rti", .. })
}

/// Splits a function's code (before branch relaxation) into pieces that
/// each fit a ROM bank. Cuts fall on labels; a piece that would fall
/// through into the next ends with `jml` to it; a branch to a label in
/// another piece becomes `jml` (a conditional one skips over it on the
/// inverted condition); a jump-table entry for a label in another piece goes
/// through a `jml` trampoline in the table's piece (`jmp (abs,x)` stays in
/// the program bank).
fn split_function(lines: Vec<Line>, fresh: &mut u32) -> Result<Vec<Vec<Line>>, String> {
    // Leaves room for the jml conversions and branch relaxation.
    const TARGET: u32 = 0x5800;
    let mut chunks: Vec<Vec<Line>> = vec![Vec::new()];
    let mut size = 0u32;
    let mut prev_indirect = false;
    for l in lines {
        let cut_here = matches!(l, Line::Label(_)) && size >= TARGET && !prev_indirect;
        if cut_here {
            chunks.push(Vec::new());
            size = 0;
        }
        prev_indirect = matches!(l, Line::Inst { mode: Mode::AbsIndX(_), .. }) || (prev_indirect && matches!(l, Line::Label(_)));
        size += code_bytes(std::slice::from_ref(&l));
        chunks.last_mut().unwrap().push(l);
    }
    // Which piece defines each label.
    let mut home: HashMap<String, usize> = HashMap::new();
    for (ci, c) in chunks.iter().enumerate() {
        for l in c {
            if let Line::Label(n) = l {
                home.insert(n.clone(), ci);
            }
        }
    }
    let n = chunks.len();
    // Every piece after the first starts with the label it was cut at.
    let firsts: Vec<Option<String>> = chunks
        .iter()
        .map(|c| match c.first() {
            Some(Line::Label(l)) => Some(l.clone()),
            _ => None,
        })
        .collect();
    // WLA-DX labels starting with `_` are local to their section: a label
    // reached from another piece gets a global alias at its definition.
    let alias = |l: &str| format!("lcx{}", l.trim_start_matches('_'));
    let mut crossed: HashSet<String> = HashSet::new();
    for (ci, c) in chunks.iter().enumerate() {
        for l in c {
            match l {
                Line::Inst { mode: Mode::Label(t), .. } if home.get(t).is_some_and(|&h| h != ci) => {
                    crossed.insert(t.clone());
                }
                Line::Data(text, _) if text.trim_start().starts_with(".dw") => {
                    for e in text.trim_start()[3..].split(',') {
                        let e = e.trim();
                        if home.get(e).is_some_and(|&h| h != ci) {
                            crossed.insert(e.to_string());
                        }
                    }
                }
                _ => {}
            }
        }
        if ci > 0 {
            if let Some(f) = &firsts[ci] {
                crossed.insert(f.clone());
            }
        }
    }
    let target = |l: &str| if l.starts_with('_') { alias(l) } else { l.to_string() };
    let mut out: Vec<Vec<Line>> = Vec::with_capacity(n);
    for (ci, c) in chunks.into_iter().enumerate() {
        let mut o: Vec<Line> = Vec::with_capacity(c.len() + 8);
        let mut trampolines: Vec<Line> = Vec::new();
        for l in c {
            match &l {
                Line::Inst { mnem, mode: Mode::Label(t), .. } if home.get(t).is_some_and(|&h| h != ci) => {
                    if asm::is_cond_branch(mnem) {
                        *fresh += 1;
                        let skip = format!("__ls{}", fresh);
                        o.push(Line::inst(asm::invert_branch(mnem), Mode::Label(skip.clone())));
                        o.push(Line::inst("jml", Mode::Long(asm::Expr::Sym(target(t), 0))));
                        o.push(Line::Label(skip));
                    } else if matches!(*mnem, "bra" | "brl" | "jmp") {
                        o.push(Line::inst("jml", Mode::Long(asm::Expr::Sym(target(t), 0))));
                    } else {
                        o.push(l.clone());
                    }
                }
                Line::Data(text, bytes) if text.trim_start().starts_with(".dw") => {
                    let entries: Vec<String> = text.trim_start()[3..].split(',').map(|e| e.trim().to_string()).collect();
                    let fixed: Vec<String> = entries
                        .into_iter()
                        .map(|e| {
                            if home.get(&e).is_some_and(|&h| h != ci) {
                                *fresh += 1;
                                let tr = format!("__lt{}", fresh);
                                trampolines.push(Line::Label(tr.clone()));
                                trampolines.push(Line::inst("jml", Mode::Long(asm::Expr::Sym(target(&e), 0))));
                                tr
                            } else {
                                e
                            }
                        })
                        .collect();
                    o.push(Line::Data(format!("  .dw {}", fixed.join(", ")), *bytes));
                }
                Line::Label(name) if crossed.contains(name) && name.starts_with('_') => {
                    let a = alias(name);
                    o.push(l);
                    o.push(Line::Label(a));
                }
                _ => o.push(l),
            }
        }
        // Falling through into the next piece.
        if ci + 1 < n && !o.iter().rev().find(|l| matches!(l, Line::Inst { .. } | Line::Data(..))).is_some_and(is_transfer) {
            match firsts[ci + 1].clone() {
                Some(lbl) => o.push(Line::inst("jml", Mode::Long(asm::Expr::Sym(target(&lbl), 0)))),
                None => return Err("internal: a split piece does not start with a label".into()),
            }
        }
        o.extend(trampolines);
        let mut f2 = *fresh;
        relax_branches(&mut o, &mut f2);
        *fresh = f2;
        let b = code_bytes(&o);
        if b > BANK_BYTES {
            return Err(format!("a single stretch of this function compiles to {} bytes, more than a {}-byte ROM bank: split the function", b, BANK_BYTES));
        }
        out.push(o);
    }
    Ok(out)
}

/// Library functions that never call back into the program: calls to them
/// need no protection against re-entry.
pub fn may_call_back(name: &str) -> bool {
    name.starts_with("lcc_asm_calls_")
        || !name.starts_with("lcc_asm_")
            && !matches!(
                name,
                "printf"
                    | "sprintf"
                    | "snprintf"
                    | "fprintf"
                    | "puts"
                    | "putchar"
                    | "memcpy"
                    | "memmove"
                    | "memset"
                    | "memcmp"
                    | "strlen"
                    | "strcpy"
                    | "strncpy"
                    | "strcat"
                    | "strcmp"
                    | "strncmp"
                    | "strchr"
                    | "abs"
                    | "atoi"
                    | "malloc"
                    | "free"
                    | "calloc"
                    | "exit"
                    | "abort"
                    | "rand"
                    | "srand"
            )
}

pub(crate) fn interp_add(base: u32, delta: i64) -> u32 {
    (base & 0xff_0000) | (((base & 0xffff) as i64 + delta) as u32 & 0xffff)
}

/// A function's C name: private symbols carry a `lcs<tag>_<unit>_` prefix.
pub fn c_name(sym: &str) -> &str {
    if let Some(rest) = sym.strip_prefix("lcs") {
        if let Some(i) = rest.find('_') {
            let after = &rest[i + 1..];
            let digits = after.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && after[digits..].starts_with('_') {
                return &after[digits + 1..];
            }
            // (opt/src/late.rs)
            if after.starts_with('k') && after.ends_with("_shifted") {
                return "(table of shifts)";
            }
        }
    }
    sym
}

fn sanitize(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

/// Whether a call through a pointer may reach `f`: calling a function through
/// an incompatible type is undefined, so the argument kinds must agree.
fn call_matches(f: &Func, inst: &Inst) -> bool {
    match inst {
        Inst::Call { dst, arg_kinds, sret, .. } => {
            f.address_taken && !f.variadic && f.params == *arg_kinds && f.sret.is_some() == sret.is_some() && (dst.is_none() || f.ret.is_some())
        }
        _ => false,
    }
}

/// Functions reachable from an interrupt root get their own copies
/// (`name__nmi`) for the interrupt context: static frames are not
/// reentrant, so a function the NMI shares with main-line code would have its
/// frame overwritten when the NMI arrives while main-line code is inside it.
///
/// A pointer holds the address of the main-line function, so a call through a
/// pointer in interrupt code compares it with every function it may reach and
/// calls that function's copy; only a pointer to code outside the module is
/// still called through. Likewise main-line code that calls an interrupt
/// handler directly gets its own copy of it (`name__main`).
///
/// Assembly has one name for a function. Those it may call back from an
/// interrupt are returned: their 816-tcc entry must go on to the copy when an
/// interrupt is running (F45).
pub fn clone_for_interrupts(m: &mut Module, callbacks: &Callbacks) -> HashSet<String> {
    let index: HashMap<String, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.clone(), i)).collect();
    let roots: Vec<usize> = m.funcs.iter().enumerate().filter(|(_, f)| f.interrupt).map(|(i, _)| i).collect();
    if roots.is_empty() {
        return HashSet::new();
    }
    let known = !matches!(callbacks, Callbacks::Unknown);
    let mut called_back: BTreeSet<usize> = BTreeSet::new();
    let mut reach: BTreeSet<usize> = BTreeSet::new();
    let mut stack = roots.clone();
    while let Some(v) = stack.pop() {
        for i in m.funcs[v].blocks.iter().flat_map(|b| &b.insts) {
            let Inst::Call { callee, .. } = i else { continue };
            let mut targets: Vec<usize> = match callee {
                Callee::Direct(n) => index.get(n).copied().into_iter().collect(),
                Callee::Indirect(_) => (0..m.funcs.len()).filter(|&j| call_matches(&m.funcs[j], i)).collect(),
            };
            let external = match callee {
                Callee::Direct(n) if index.contains_key(n) => None,
                Callee::Direct(n) => Some(Some(n.as_str())),
                Callee::Indirect(_) => Some(None),
            };
            if let (Some(name), true) = (external, known) {
                let back = (0..m.funcs.len()).filter(|&j| !roots.contains(&j) && callbacks.calls_back(name, &m.funcs[j]));
                let back: Vec<usize> = back.collect();
                called_back.extend(&back);
                targets.extend(back);
            }
            for j in targets {
                if !roots.contains(&j) && reach.insert(j) {
                    stack.push(j);
                }
            }
        }
    }
    let copy = |f: &Func, suffix: &str, interrupt: bool| {
        let mut g = f.clone();
        g.name = format!("{}{}", f.name, suffix);
        g.exported = false;
        g.address_taken = false;
        g.interrupt = interrupt;
        g
    };
    // Handlers main-line code calls directly, there or in such a copy.
    let mut main_copies: BTreeSet<usize> = BTreeSet::new();
    let mut stack: Vec<usize> = (0..m.funcs.len()).filter(|v| !roots.contains(v)).collect();
    while let Some(v) = stack.pop() {
        for i in m.funcs[v].blocks.iter().flat_map(|b| &b.insts) {
            if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                if let Some(&j) = index.get(n) {
                    if roots.contains(&j) && main_copies.insert(j) {
                        stack.push(j);
                    }
                }
            }
        }
    }
    let to_nmi: HashSet<String> = reach.iter().map(|&i| m.funcs[i].name.clone()).collect();
    let to_main: HashSet<String> = main_copies.iter().map(|&i| m.funcs[i].name.clone()).collect();
    // What a pointer called in interrupt code may hold, and what to call.
    let targets: Vec<Func> = m.funcs.iter().filter(|f| f.address_taken).cloned().collect();
    let clones: Vec<Func> = reach
        .iter()
        .map(|&i| Func { address_taken: called_back.contains(&i), ..copy(&m.funcs[i], NMI_COPY, true) })
        .chain(main_copies.iter().map(|&i| copy(&m.funcs[i], "__main", false)))
        .collect();
    let called_back = called_back.iter().map(|&i| m.funcs[i].name.clone()).collect();
    m.funcs.extend(clones);
    for f in &mut m.funcs {
        let (renamed, suffix) = if f.interrupt { (&to_nmi, NMI_COPY) } else { (&to_main, "__main") };
        for i in f.blocks.iter_mut().flat_map(|b| &mut b.insts) {
            if let Inst::Call { callee: Callee::Direct(n), .. } = i {
                if renamed.contains(n.as_str()) {
                    n.push_str(suffix);
                }
            }
        }
        if f.interrupt {
            dispatch_pointer_calls(f, &targets, &to_nmi);
        }
    }
    called_back
}

/// PVSnesLib functions (4.6.0 to 4.8.0) that read past their arguments, and so
/// get whatever their caller has on the stack there: a number of arguments,
/// and what has to follow them for the function to do what it should.
fn pad_arguments(m: &mut Module) {
    enum Pad {
        /// The last argument is read one place too high.
        Again,
        /// The last argument is a byte and read as 16 bits.
        Zero,
    }
    let defined: HashSet<String> = m.funcs.iter().map(|f| f.name.clone()).collect();
    for i in m.funcs.iter_mut().flat_map(|f| &mut f.blocks).flat_map(|b| &mut b.insts) {
        let Inst::Call { callee: Callee::Direct(name), args, arg_tys, arg_kinds, .. } = i else { continue };
        let (count, pad) = match name.as_str() {
            "setModeHdmaGradient" => (1, Pad::Again),
            "oamMetaDraw8" => (5, Pad::Again),
            "consoleSetTextPal" => (3, Pad::Zero),
            "consoleSetvwTextMapAttr" => (1, Pad::Zero),
            _ => continue,
        };
        if defined.contains(name) || [args.len(), arg_tys.len(), arg_kinds.len()] != [count; 3] {
            continue;
        }
        args.push(match pad {
            Pad::Again => args[count - 1].clone(),
            Pad::Zero => Operand::Imm(0),
        });
        arg_tys.push(arg_tys[count - 1]);
        arg_kinds.push(arg_kinds[count - 1]);
    }
}

/// The label that marks code as from a line of a file (`-g`): the module's
/// prefix, `at_main_c_120_7` for main.c, line 120, and a number.
fn place_label(m: &Module, (file, line): (u32, u32), n: u32) -> String {
    let name = place_name(&m.files, file as usize);
    format!("{}at_{name}_{line}_{n}:", m.private)
}

/// What labels call a source file: `main_c`, or `player_main_c` if another
/// folder has a `main.c` too.
fn place_name(files: &[String], file: usize) -> String {
    let parts = |k: usize| files.get(k).map_or("", |f| f.as_str()).rsplit(['/', '\\']);
    let twice = (0..files.len()).any(|k| k != file && files[k] != files[file] && parts(k).next() == parts(file).next());
    let mut name: Vec<&str> = parts(file).take(if twice { usize::MAX } else { 1 }).filter(|p| !matches!(*p, "" | "." | "..")).collect();
    name.reverse();
    name.join("_").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// The file (its number among `files`) and the line that one of the labels of
/// `-g` names.
pub fn place_of(files: &[String]) -> impl Fn(&str) -> Option<(usize, u32)> {
    let names: HashMap<String, usize> = (0..files.len()).rev().map(|k| (place_name(files, k), k)).collect();
    move |label| {
        let (_, place) = label.strip_prefix("lcs")?.split_once("_at_")?;
        let (place, _) = place.rsplit_once('_')?;
        let (name, line) = place.rsplit_once('_')?;
        Some((*names.get(name)?, line.parse().ok()?))
    }
}

/// In interrupt code, turns each call through a pointer into a comparison
/// with the functions it may reach (`targets`) and a direct call of the
/// interrupt copy, falling back to the pointer itself (foreign code).
fn dispatch_pointer_calls(f: &mut Func, targets: &[Func], copied: &HashSet<String>) {
    let mut work: Vec<usize> = (0..f.blocks.len()).collect();
    while let Some(bi) = work.pop() {
        let is_target = |i: &Inst| matches!(i, Inst::Call { callee: Callee::Indirect(_), .. }) && targets.iter().any(|t| call_matches(t, i));
        let Some(k) = f.blocks[bi].insts.iter().position(is_target) else { continue };
        let rest = f.blocks[bi].insts.split_off(k + 1);
        let call = f.blocks[bi].insts.pop().unwrap();
        let Inst::Call { callee: Callee::Indirect(ptr), .. } = &call else { unreachable!() };
        let ptr = ptr.clone();
        let place = call.place();
        let push = |f: &mut Func, insts: Vec<Inst>, term: Term| {
            f.blocks.push(Block { insts, term, place });
            BlockId(f.blocks.len() as u32 - 1)
        };
        let term = std::mem::replace(&mut f.blocks[bi].term, Term::Unreachable);
        let tail = push(f, rest, term);
        work.push(tail.0 as usize);
        let mut next = push(f, vec![call.clone()], Term::Jmp(tail));
        for t in targets.iter().filter(|t| call_matches(t, &call)) {
            let mut direct = call.clone();
            if let Inst::Call { callee, .. } = &mut direct {
                *callee = Callee::Direct(if copied.contains(&t.name) { format!("{}{NMI_COPY}", t.name) } else { t.name.clone() });
            }
            let hit = push(f, vec![direct], Term::Jmp(tail));
            let test = Term::BrCmp { cc: Cond::Eq, ty: IrTy::Ptr, a: ptr.clone(), b: Operand::Global(t.name.clone(), 0), t: hit, f: next };
            next = push(f, vec![], test);
        }
        f.blocks[bi].term = Term::Jmp(next);
    }
}

pub fn compile_module(m: &Module, opts: &Options) -> Output {
    let mut owned = m.clone();
    pad_arguments(&mut owned);
    let nmi_entries = clone_for_interrupts(&mut owned, &opts.callbacks);
    let tag = sanitize(&opts.tag);
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut oversized: Vec<(String, u32)> = Vec::new();

    // Recursion: components of the call graph (with callbacks through
    // external code), the functions interrupts reach, and the candidates
    // for a frame on the hardware stack.
    let sccs = recursive_components(&owned, &opts.callbacks);
    let mut scc_index: Vec<Option<usize>> = vec![None; owned.funcs.len()];
    for (k, comp) in sccs.iter().enumerate() {
        for &v in comp {
            scc_index[v] = Some(k);
        }
    }
    let interrupt_funcs = interrupt_reach(&owned);
    // Recursion within the C program itself (direct calls and calls through
    // pointers) gets frames on the hardware stack. A cycle only through
    // callbacks from external code keeps static frames, saved around the
    // external calls.
    let real: HashSet<usize> = recursive_components(&owned, &Callbacks::Named(HashSet::new())).into_iter().flatten().collect();
    let dyn_cand: Vec<bool> = owned.funcs.iter().enumerate().map(|(v, f)| real.contains(&v) && !interrupt_funcs.contains(&f.name) && !f.variadic).collect();
    for (v, f) in owned.funcs.iter_mut().enumerate() {
        if dyn_cand[v] {
            dynframe::materialize_slot_addresses(f);
        }
    }
    let m = &owned;

    // Which globals are near (bank $7E): our own .bss definitions.
    let near_globals: HashSet<String> = m.near_globals().map(|g| g.name.clone()).collect();

    // Allocation per function.
    // Allocate callees before callers so a call clobbers only its callee
    // tree's direct-page words.
    let index: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let callees: Vec<Vec<Option<usize>>> = m
        .funcs
        .iter()
        .map(|f| {
            let mut v = Vec::new();
            for b in &f.blocks {
                for i in &b.insts {
                    if let Inst::Call { callee, .. } = i {
                        v.push(match callee {
                            Callee::Direct(n) => index.get(n.as_str()).copied(),
                            Callee::Indirect(_) => None,
                        });
                    }
                }
            }
            v
        })
        .collect();
    let mut post = Vec::new();
    let mut state = vec![0u8; m.funcs.len()];
    fn visit(v: usize, callees: &[Vec<Option<usize>>], state: &mut [u8], post: &mut Vec<usize>) {
        state[v] = 1;
        for c in callees[v].iter().flatten() {
            if state[*c] == 0 {
                visit(*c, callees, state, post);
            }
        }
        state[v] = 2;
        post.push(v);
    }
    for v in 0..m.funcs.len() {
        if state[v] == 0 {
            visit(v, &callees, &mut state, &mut post);
        }
    }
    let all_dp: Vec<u8> = DP_POOL.to_vec();
    let mut trans: Vec<Option<Vec<u8>>> = vec![None; m.funcs.len()];
    let mut allocs_opt: Vec<Option<Alloc>> = (0..m.funcs.len()).map(|_| None).collect();
    let mut is_dyn = vec![false; m.funcs.len()];
    let mut slot_x = vec![false; m.funcs.len()];
    // The absolute direct-page words a call into a dynamic-frame function
    // may change: those of the static-frame code its component calls (its
    // own words are in its frame).
    let scc_trans = |k: usize, trans: &[Option<Vec<u8>>], is_dyn: &[bool]| -> Vec<u8> {
        let mut t: Vec<u8> = Vec::new();
        for &u in &sccs[k] {
            if !is_dyn[u] {
                return all_dp.clone();
            }
            for c in &callees[u] {
                let words = match c {
                    Some(j) if scc_index[*j] == Some(k) => continue,
                    Some(j) => trans[*j].clone().unwrap_or_else(|| all_dp.clone()),
                    None => all_dp.clone(),
                };
                for w in words {
                    if !t.contains(&w) {
                        t.push(w);
                    }
                }
            }
        }
        t
    };
    let is_near = |g: &str| near_globals.contains(g);
    let mut rewritten: Vec<(usize, Func)> = Vec::new();
    let frames = |slot_x| alloc::Frames { slot_x, near: &is_near, pushes: &|_| false };
    for &v in &post {
        if dyn_cand[v] {
            // Its direct-page words are its own (relative to its frame), so
            // no call clobbers them.
            let none = |_: &Callee| Vec::new();
            let mut a = alloc::allocate_ext(&m.funcs[v], DP_POOL, &none, &|_, _| None, frames(false));
            if dynframe::needs_slot_x(&a) {
                a = alloc::allocate_ext(&m.funcs[v], DP_POOL, &none, &|_, _| None, frames(true));
                slot_x[v] = true;
            }
            if dynframe::homes_near(&a, &m.funcs[v]) {
                a.clean8 = alloc::clean8_ext(&m.funcs[v], true);
                is_dyn[v] = true;
                allocs_opt[v] = Some(a);
                continue;
            }
            slot_x[v] = false;
        }
        let clobber = |c: &Callee| -> Vec<u8> {
            match c {
                Callee::Direct(n) => match index.get(n.as_str()) {
                    Some(&j) if is_dyn[j] => scc_trans(scc_index[j].unwrap(), &trans, &is_dyn),
                    Some(&j) => trans[j].clone().unwrap_or_else(|| all_dp.clone()),
                    None => all_dp.clone(),
                },
                Callee::Indirect(_) => all_dp.clone(),
            }
        };
        let wants = |c: &Callee, k: usize| -> Option<alloc::Home> {
            let Callee::Direct(n) = c else { return None };
            let j = *index.get(n.as_str())?;
            let r = m.funcs[j].param_regs.get(k).copied().flatten()?;
            allocs_opt[j].as_ref().filter(|_| !is_dyn[j]).map(|a| a.homes[r.0 as usize])
        };
        // (Around the calls of a recursive function its frame is saved.)
        let pushes = |c: &Callee| scc_index[v].is_none() && !matches!(c, Callee::Direct(n) if index.contains_key(n.as_str()));
        let frames = alloc::Frames { slot_x: false, near: &is_near, pushes: &pushes };
        let allocate = |f: &Func| alloc::allocate_ext(f, DP_POOL, &clobber, &wants, frames);
        let mut a = allocate(&m.funcs[v]);
        if let Some((f, better)) = opts.copies.then(|| around::put_away(&m.funcs[v], &a, &allocate)).flatten() {
            rewritten.push((v, f));
            a = better;
        }
        let mut t = a.dp_used.clone();
        for &w in abi_result_words(&m.funcs[v]) {
            if !t.contains(&w) {
                t.push(w);
            }
        }
        for c in &callees[v] {
            let words = match c {
                Some(j) if is_dyn[*j] => scc_trans(scc_index[*j].unwrap(), &trans, &is_dyn),
                Some(j) => trans[*j].clone().unwrap_or_else(|| all_dp.clone()),
                None => all_dp.clone(),
            };
            for w in words {
                if !t.contains(&w) {
                    t.push(w);
                }
            }
        }
        trans[v] = Some(t);
        allocs_opt[v] = Some(a);
    }
    let allocs: Vec<Alloc> = allocs_opt.into_iter().map(|a| a.unwrap()).collect();
    let mut with_moves = m.clone();
    for (v, f) in rewritten {
        with_moves.funcs[v] = f;
    }
    let m = &with_moves;
    if std::env::var_os("LOOMCC_DEBUG_ALLOC").is_some() {
        for (f, a) in m.funcs.iter().zip(&allocs) {
            eprintln!("{}", loomcc_ir::print_func(f));
            for (i, h) in a.homes.iter().enumerate() {
                if *h != alloc::Home::None || a.forwarded[i] {
                    eprintln!("  %{} {:?}{}", i, h, if a.forwarded[i] { " fwd" } else { "" });
                }
            }
        }
    }

    let mut funcs = HashMap::new();
    for (f, a) in m.funcs.iter().zip(&allocs) {
        funcs.insert(
            f.name.clone(),
            FuncInfo {
                frame_sym: format!("lcf_{}", f.name),
                body_label: format!("lcb_{}", f.name),
                params: f.params.clone(),
                variadic: f.variadic,
                param_offsets: a.param_offsets.clone(),
                sret_offset: a.sret_offset,
                ret: f.ret,
                has_abi_entry: has_abi_entry(f),
                param_homes: f.param_regs.iter().map(|r| r.map(|r| a.homes[r.0 as usize])).collect(),
                sret_home: f.sret_reg.map(|r| a.homes[r.0 as usize]),
                dyn_frame: None,
                dyn_slot_x: false,
                dyn_base: 0,
            },
        );
    }
    for (v, f) in m.funcs.iter().enumerate() {
        if is_dyn[v] {
            let fi = funcs.get_mut(&f.name).unwrap();
            fi.dyn_frame = Some(dynframe::frame_base(&allocs[v]) + allocs[v].frame_size);
            fi.dyn_base = dynframe::frame_base(&allocs[v]);
            fi.dyn_slot_x = slot_x[v];
        }
    }

    // The compiled stack: frames placed by call-graph depth (dynamic
    // frames live on the hardware stack instead).
    let static_sizes: Vec<u32> = (0..m.funcs.len()).map(|v| if is_dyn[v] { 0 } else { allocs[v].frame_size }).collect();
    let (frame_base, cstack_bytes) = place_frames(m, &static_sizes, &opts.callbacks);

    let externs = m.extern_funcs.iter().map(|(n, p, _, _)| (n.clone(), p.clone())).collect();
    let mut scc_of = HashMap::new();
    let mut scc_members = Vec::new();
    for comp in &sccs {
        let id = scc_members.len();
        let mut members = Vec::new();
        for &v in comp {
            scc_of.insert(m.funcs[v].name.clone(), id);
            members.push((m.funcs[v].name.clone(), allocs[v].frame_size));
        }
        scc_members.push(members);
        // Stack use per level of recursion.
        let per_call: Vec<(String, u32)> = comp
            .iter()
            .filter(|&&v| is_dyn[v] && real.contains(&v))
            .map(|&v| {
                let f = &m.funcs[v];
                (f.name.clone(), dynframe::frame_base(&allocs[v]) + allocs[v].frame_size + 5 + dynframe::arg_bytes(&f.params, f.sret.is_some()))
            })
            .collect();
        if !per_call.is_empty() {
            let names: Vec<String> = comp.iter().filter(|v| real.contains(v)).map(|&v| format!("'{}'", c_name(&m.funcs[v].name))).collect();
            let worst = per_call.iter().map(|p| p.1).max().unwrap();
            let levels = opts.stack_budget / worst.max(1);
            warnings.push(format!(
                "recursion through {}: each call takes up to {} bytes of hardware stack and the depth is not bounded at compile time ({} levels fit in the {}-byte stack budget)",
                names.join(", "),
                worst,
                levels,
                opts.stack_budget
            ));
        }
    }
    // The alignment that the program asks for: the CPU itself needs none.
    let wanted = |g: &Global| g.align.max(1);
    let mut bss: Vec<&Global> = m.globals.iter().filter(|g| g.init.is_some() && g.section == Section::Bss).collect();
    // Those that ask for more than the CPU does come first.
    bss.sort_by_key(|g| std::cmp::Reverse(wanted(g)));
    // The bytes in front of each.
    let mut gaps = Vec::new();
    let mut bss_bytes = 0u32;
    for g in &bss {
        gaps.push(bss_bytes.wrapping_neg() & (wanted(g) - 1));
        bss_bytes += gaps[gaps.len() - 1] + g.size.max(1);
    }
    let clear_bss = bss.first().map(|g| (opts.entry.clone(), g.name.clone(), (bss_bytes + 1) & !1));
    let mut taken = tidy::taken(&funcs);
    // (What is defined elsewhere has its arguments on the stack.)
    taken.extend(m.extern_funcs.iter().map(|e| (e.0.clone(), 0)));
    let mi = ModuleInfo {
        funcs,
        near_globals,
        tag: tag.clone(),
        frame_base: frame_base.clone(),
        externs,
        interrupt_funcs,
        scc_of,
        scc_members,
        clear_bss,
        nmi_entries,
        taken,
        in_line: opts.copies,
    };

    let mut out = String::new();
    let _ = writeln!(out, "; generated by loomcc");
    out.push_str(".include \"hdr.asm\"\n.accu 16\n.index 16\n.16bit\n");
    let _ = writeln!(out, ".BASE ${:02X}", opts.rom_base);
    let cstack = format!("lcc_cstack_{}", tag);
    let mut helpers: BTreeSet<Helper> = BTreeSet::new();
    let mut sizes = Sizes::default();
    let mut fresh = 0u32;
    let mut places = 0u32;
    for (fi, (f, a)) in m.funcs.iter().zip(&allocs).enumerate() {
        let info = &mi.funcs[&f.name];
        let volatile = volatile_symbols(f, &mi.frame_symbol(&f.name));
        let g = generate(f, a, &mi, format!("{}f{}", tag, fi), info.has_abi_entry, &volatile, opts.copies);
        errors.extend(g.errors.iter().map(|e| format!("{}: {}", f.name, e)));
        if info.dyn_frame.is_some() {
            let fs = mi.frame_symbol(&f.name);
            let mut text = String::new();
            for l in &g.lines {
                print_line(l, &mut text);
            }
            if text.contains(&fs) {
                errors.push(format!("{}: internal: a static frame reference in a function with a stack frame", f.name));
            }
        }
        helpers.extend(g.helpers.iter().copied());
        let mut lines = g.lines;
        let frame = tidy::Frame::of(f, &a.homes, mi.frame_symbol(&f.name));
        peephole(&mut lines, &volatile);
        tidy::tidy(&mut lines, &volatile, tidy::Outside { results: tidy::results(f, info.has_abi_entry), taken: &mi.taken, frame: &frame });
        peephole(&mut lines, &volatile);
        let unsplit = lines.clone();
        tail_calls(&mut lines);
        relax_branches(&mut lines, &mut fresh);
        for _ in 0..if opts.copies { 2 } else { 0 } {
            if !copies::copy_blocks(&mut lines, &mut fresh) {
                break;
            }
            relax_branches(&mut lines, &mut fresh);
        }
        let bytes = code_bytes(&lines);
        // A function larger than a ROM bank goes into several sections
        // (F28); the driver first retries without inlining into it.
        let chunks = if bytes > BANK_BYTES {
            oversized.push((f.name.clone(), bytes));
            match split_function(unsplit, &mut fresh) {
                Ok(c) => c,
                Err(e) => {
                    errors.push(format!("{}: {}", f.name, e));
                    vec![lines]
                }
            }
        } else {
            vec![lines]
        };
        sizes.code.push((c_name(&f.name).to_string(), chunks.iter().map(|c| code_bytes(c)).sum()));
        for (ci, chunk) in chunks.iter().enumerate() {
            let _ = write!(out, "\n; {}: {} bytes", f.name, code_bytes(chunk));
            if ci == 0 {
                let _ = writeln!(out, "\n.SECTION \"lcc.{}\" SUPERFREE", f.name);
            } else {
                let _ = writeln!(out, "\n.SECTION \"lcc.{}.part{}\" SUPERFREE", f.name, ci);
            }
            let mut last = None;
            for l in chunk {
                if let Line::Inst { at, .. } = l {
                    if let Some(at) = at.get().filter(|at| last != Some(*at)) {
                        last = Some(at);
                        places += 1;
                        let _ = writeln!(out, "{}", place_label(m, at, places));
                    }
                }
                print_line(&resolve_frames(l, &frame_base, &cstack), &mut out);
            }
            out.push_str(".ENDS\n");
        }
    }
    warnings.extend(m.asm.iter().flat_map(|(_, t)| out_of_reach(m, t)));
    for (name, text) in m.asm.iter().filter_map(|(n, t)| Some((n.as_ref()?, t))) {
        // Whatever the widths were at its end.
        let _ = writeln!(out, "\n.SECTION \"lcc.{name}\" SUPERFREE\n{name}:\n{}\n  rep #$30\n  rtl\n.ENDS", text.trim_end());
    }
    for h in &helpers {
        out.push_str(&helper_text(*h, &mi.helper_name(*h), &mi));
    }

    // Data.
    let data: Vec<&Global> = m.globals.iter().filter(|g| g.init.is_some() && g.section == Section::Data).collect();
    let rodata: Vec<&Global> = m.globals.iter().filter(|g| g.init.is_some() && g.section == Section::Rodata).collect();
    // Sections are placed whole in one bank: small ones, so that a program's
    // tables can fill several banks (F48).
    let mut room = 0;
    let mut sections = 0;
    let bank = if opts.rom_base & 0x40 != 0 { 2 * BANK_BYTES } else { BANK_BYTES };
    let data_bytes: u32 = data.iter().map(|g| g.size).sum();
    if data_bytes > bank {
        errors.push(format!(
            "{data_bytes} bytes of initialised variables: the start-up code copies them to RAM from one ROM bank, {bank} bytes at most (make tables that do not change 'const')"
        ));
    }
    for g in &rodata {
        if g.size > bank {
            errors.push(format!("'{}' is {} bytes, more than a {}-byte ROM bank: split it", c_name(&g.name), g.size, bank));
        }
        if sections == 0 || g.size > room || wanted(g) > 1 {
            if sections > 0 {
                out.push_str(".ENDS\n");
            }
            let align = match wanted(g) {
                1 => String::new(),
                n => format!(" ALIGN {n}"),
            };
            let _ = writeln!(out, "\n.SECTION \"lcc.rodata{}.{}\" SUPERFREE{align}", sections, tag);
            sections += 1;
            room = RODATA_SECTION;
        }
        room = room.saturating_sub(g.size);
        let _ = writeln!(out, "{}:", g.name);
        emit_bytes(&mut out, g);
    }
    if sections > 0 {
        out.push_str(".ENDS\n");
    }
    out.push_str("\n.BASE $00\n");
    if !data.is_empty() {
        out.push_str(".RAMSECTION \"ram{WLA_FILENAME}.data\" APPENDTO \"globram.data\"\n");
        for g in &data {
            let _ = writeln!(out, "{} dsb {}", g.name, g.size.max(1));
        }
        out.push_str(".ENDS\n");
        let _ = writeln!(out, ".BASE ${:02X}", opts.rom_base);
        out.push_str(".SECTION \"{WLA_FILENAME}.data\" APPENDTO \"glob.data\"\n");
        for g in &data {
            emit_bytes(&mut out, g);
        }
        out.push_str(".ENDS\n.BASE $00\n");
    }
    if !bss.is_empty() {
        let align = match wanted(bss[0]) {
            1 => String::new(),
            n => format!(" ALIGN {n}"),
        };
        let _ = writeln!(out, ".RAMSECTION \".bss\" BANK $7E SLOT 2{align}");
        for (k, (g, gap)) in bss.iter().zip(&gaps).enumerate() {
            if *gap > 0 {
                let _ = writeln!(out, "lcc_gap{k}_{tag} dsb {gap}");
            }
            let _ = writeln!(out, "{} dsb {}", g.name, g.size.max(1));
        }
        if bss_bytes & 1 != 0 {
            // The entry function clears whole words.
            let _ = writeln!(out, "lcc_bsspad_{} dsb 1", tag);
        }
        out.push_str(".ENDS\n");
    }
    for irq in [false, true] {
        if helpers.iter().any(|h| matches!(h, Helper::A32(_, i) if *i == irq)) {
            let _ = writeln!(out, ".RAMSECTION \"lcc.h32{}.{}\" BANK $7E SLOT 2", if irq { "i" } else { "" }, tag);
            let _ = writeln!(out, "lcc_h32{}_{} dsb 4", if irq { "i" } else { "" }, tag);
            out.push_str(".ENDS\n");
        }
    }
    if cstack_bytes > 0 {
        let _ = writeln!(out, ".RAMSECTION \"lcc.cstack.{}\" BANK $7E SLOT 2", tag);
        let _ = writeln!(out, "{} dsb {}", cstack, cstack_bytes);
        out.push_str(".ENDS\n");
    }
    let _ = writeln!(out, ".BASE ${:02X}", opts.rom_base);
    for (_, text) in m.asm.iter().filter(|(n, _)| n.is_none()) {
        let _ = writeln!(out, "{text}");
    }
    let list = |v: &[&Global]| v.iter().map(|g| (c_name(&g.name).to_string(), g.size)).collect();
    (sizes.constants, sizes.initialised, sizes.zeroed) = (list(&rodata), list(&data), list(&bss));
    Output { asm: out, errors, warnings, cstack_bytes, oversized, sizes }
}

fn emit_bytes(out: &mut String, g: &Global) {
    let (bytes, relocs) = g.init.as_ref().unwrap();
    let mut rel: BTreeMap<u32, &DataReloc> = BTreeMap::new();
    for r in relocs {
        rel.insert(r.offset, r);
    }
    let mut i = 0usize;
    let mut run: Vec<String> = Vec::new();
    let flush = |run: &mut Vec<String>, out: &mut String| {
        for chunk in run.chunks(16) {
            let _ = writeln!(out, "  .db {}", chunk.join(","));
        }
        run.clear();
    };
    while i < bytes.len() {
        if let Some(r) = rel.get(&(i as u32)) {
            flush(&mut run, out);
            let target = if r.addend == 0 { r.target.clone() } else { format!("{}{:+}", r.target, r.addend) };
            if r.width >= 4 {
                let _ = writeln!(out, "  .dl {}", target);
                let _ = writeln!(out, "  .db $00");
            } else {
                let _ = writeln!(out, "  .dw {}", target);
            }
            i += r.width as usize;
            continue;
        }
        run.push(format!("${:02x}", bytes[i]));
        i += 1;
    }
    flush(&mut run, out);
    if bytes.is_empty() {
        let _ = writeln!(out, "  .db $00");
    }
}

/// Replaces `lcf_<f>+n` with the compiled-stack symbol plus the frame's
/// base.
fn resolve_frames(l: &Line, bases: &HashMap<String, u32>, cstack: &str) -> Line {
    use asm::{Expr, Mode};
    let fix = |e: &Expr| -> Expr {
        match e {
            Expr::Sym(s, o) if s.starts_with("lcf_") => {
                let base = bases.get(&s[4..]).copied().unwrap_or(0);
                Expr::Sym(cstack.to_string(), base as i64 + o)
            }
            other => other.clone(),
        }
    };
    match l {
        Line::Inst { mnem, mode, wide_imm, at } => {
            let mode = match mode {
                Mode::Imm(e) => Mode::Imm(fix(e)),
                Mode::Abs(e) => Mode::Abs(fix(e)),
                Mode::AbsX(e) => Mode::AbsX(fix(e)),
                Mode::AbsY(e) => Mode::AbsY(fix(e)),
                Mode::Long(e) => Mode::Long(fix(e)),
                Mode::LongX(e) => Mode::LongX(fix(e)),
                other => other.clone(),
            };
            Line::Inst { mnem, mode, wide_imm: *wide_imm, at: *at }
        }
        other => other.clone(),
    }
}

/// Frames of functions that can be active together must not overlap: a
/// function's frame starts after every caller's frame ends (longest path in
/// the call graph). Calls to code outside the module may come back into any
/// function with an ABI entry.
fn place_frames(m: &Module, sizes: &[u32], callbacks: &Callbacks) -> (HashMap<String, u32>, u32) {
    let n = m.funcs.len();
    let index: HashMap<&str, usize> = m.funcs.iter().enumerate().map(|(i, f)| (f.name.as_str(), i)).collect();
    let mut succ: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let address_taken: Vec<usize> = m.funcs.iter().enumerate().filter(|(_, f)| f.address_taken).map(|(i, _)| i).collect();
    for (i, f) in m.funcs.iter().enumerate() {
        for b in &f.blocks {
            for inst in &b.insts {
                if let Inst::Call { callee, .. } = inst {
                    match callee {
                        Callee::Direct(name) => match index.get(name.as_str()) {
                            Some(&j) => {
                                succ[i].insert(j);
                            }
                            None => succ[i].extend(callbacks.targets(m, f, name)),
                        },
                        Callee::Indirect(_) if f.interrupt => {}
                        Callee::Indirect(_) => {
                            for &j in &address_taken {
                                succ[i].insert(j);
                            }
                        }
                    }
                }
            }
        }
    }
    // Recursion check (Tarjan-free: DFS colouring).
    let mut state = vec![0u8; n];
    fn dfs(v: usize, succ: &[BTreeSet<usize>], state: &mut [u8], cyc: &mut Vec<usize>) {
        state[v] = 1;
        for &w in &succ[v] {
            if state[w] == 1 {
                cyc.push(w);
            } else if state[w] == 0 {
                dfs(w, succ, state, cyc);
            }
        }
        state[v] = 2;
    }
    let mut cyc = Vec::new();
    for v in 0..n {
        if state[v] == 0 {
            dfs(v, &succ, &mut state, &mut cyc);
        }
    }
    let recursive: HashSet<usize> = cyc.into_iter().collect();
    for &r in &recursive {
        let _ = r; // recursive calls save and restore frames (isel)
    }
    // Longest-path placement in topological order (ignoring back edges).
    let mut base = vec![0u32; n];
    let mut order = Vec::new();
    let mut seen = vec![false; n];
    fn topo(v: usize, succ: &[BTreeSet<usize>], seen: &mut [bool], order: &mut Vec<usize>) {
        seen[v] = true;
        for &w in &succ[v] {
            if !seen[w] {
                topo(w, succ, seen, order);
            }
        }
        order.push(v);
    }
    for v in 0..n {
        if !seen[v] {
            topo(v, &succ, &mut seen, &mut order);
        }
    }
    order.reverse();
    let mut pos = vec![0usize; n];
    for (i, &v) in order.iter().enumerate() {
        pos[v] = i;
    }
    for &v in &order {
        let end = base[v] + sizes[v];
        for &w in &succ[v] {
            if pos[w] > pos[v] {
                base[w] = base[w].max(end);
            }
        }
    }
    // Interrupt roots and everything they reach get frames past all others.
    let main_top = (0..n).map(|v| base[v] + sizes[v]).max().unwrap_or(0);
    let irq: Vec<usize> = m.funcs.iter().enumerate().filter(|(_, f)| f.interrupt).map(|(i, _)| i).collect();
    if !irq.is_empty() {
        let mut reach = HashSet::new();
        let mut stack = irq.clone();
        while let Some(v) = stack.pop() {
            if reach.insert(v) {
                stack.extend(succ[v].iter().copied());
            }
        }
        for &v in &order {
            if reach.contains(&v) {
                base[v] += main_top;
            }
        }
    }
    let total = (0..n).map(|v| base[v] + sizes[v]).max().unwrap_or(0);
    let map = m.funcs.iter().enumerate().map(|(i, f)| (f.name.clone(), base[i])).collect();
    (map, total)
}

/// The symbols a function accesses as volatile (`frame` stands for all of its
/// frame slots).
fn volatile_symbols(f: &Func, frame: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for i in f.blocks.iter().flat_map(|b| &b.insts) {
        if let Inst::Load { addr, volatile: true, .. } | Inst::Store { addr, volatile: true, .. } = i {
            match &addr.base {
                Base::Global(n) => {
                    out.insert(n.clone());
                }
                Base::Slot(_) => {
                    out.insert(frame.to_string());
                }
                _ => {}
            }
        }
    }
    out
}

/// Whether the N and Z flags are set again before anything can read them.
/// Labels, branches and calls count as readers.
fn flags_dead(rest: &[Line]) -> bool {
    for l in rest {
        match l {
            Line::Comment(_) => {}
            Line::Inst { mnem, .. } => match *mnem {
                "sta" | "stx" | "sty" | "stz" | "pha" | "phx" | "phy" | "pea" | "pei" | "clc" | "sec" | "nop" => {}
                "lda" | "ldx" | "ldy" | "adc" | "sbc" | "and" | "ora" | "eor" | "cmp" | "cpx" | "cpy" | "asl" | "lsr" | "rol" | "ror" | "inc" | "dec"
                | "inx" | "iny" | "dex" | "dey" | "tax" | "tay" | "txa" | "tya" | "txy" | "tyx" | "tsc" | "xba" | "pla" | "plx" | "ply" => return true,
                _ => return false,
            },
            _ => return false,
        }
    }
    false
}

/// A call right before the return: the callee returns to our caller itself.
/// Nothing of ours is on the stack there, nor any argument.
fn tail_calls(lines: &mut Vec<Line>) {
    for k in 1..lines.len() {
        if matches!(lines[k], Line::Inst { mnem: "rtl", .. }) {
            if let Line::Inst { mnem: mnem @ "jsl", .. } = &mut lines[k - 1] {
                *mnem = "jml";
            }
        }
    }
    let mut after_jump = false;
    lines.retain(|l| {
        let dead = after_jump && matches!(l, Line::Inst { mnem: "rtl", .. });
        after_jump = matches!(l, Line::Inst { mnem: "jml", .. });
        !dead
    });
}

/// Small clean-ups on the emitted lines. `volatile`: symbols whose every
/// access must stay.
fn peephole(lines: &mut Vec<Line>, volatile: &HashSet<String>) {
    use asm::Mode;
    let mut changed = true;
    while changed {
        changed = false;
        let mut i = 0;
        while i + 1 < lines.len() {
            // rep #$20 ; sep #$20  →  (nothing)
            if let (Line::Inst { mnem: "rep", mode: Mode::Imm(a), .. }, Line::Inst { mnem: "sep", mode: Mode::Imm(b), .. }) = (&lines[i], &lines[i + 1]) {
                if a == b {
                    lines.drain(i..i + 2);
                    changed = true;
                    continue;
                }
            }
            // and #a ; and #b  →  and #(a & b)
            if let (
                Line::Inst { mnem: "and", mode: Mode::Imm(asm::Expr::Num(a)), wide_imm: wa, at },
                Line::Inst { mnem: "and", mode: Mode::Imm(asm::Expr::Num(b)), wide_imm: wb, .. },
            ) = (&lines[i], &lines[i + 1])
            {
                if wa == wb {
                    let mode = Mode::Imm(asm::Expr::Num(a & b));
                    lines[i] = Line::Inst { mnem: "and", mode, wide_imm: *wa, at: *at };
                    lines.remove(i + 1);
                    changed = true;
                    continue;
                }
            }
            // bra L ; L:  →  L:
            if let (Line::Inst { mnem: "bra", mode: Mode::Label(t), .. }, Line::Label(l)) = (&lines[i], &lines[i + 1]) {
                if t == l {
                    lines.remove(i);
                    changed = true;
                    continue;
                }
            }
            // sta X ; lda X → sta X, when nothing reads the flags `lda` sets
            // (they would be those of an earlier instruction: F38, F40).
            if let (Line::Inst { mnem: "sta", mode: m1, .. }, Line::Inst { mnem: "lda", mode: m2, .. }) = (&lines[i], &lines[i + 1]) {
                let removable = match m1 {
                    Mode::Dp(_) => true,
                    Mode::Abs(asm::Expr::Sym(n, _)) => !volatile.contains(n),
                    _ => false,
                };
                if m1 == m2 && removable && flags_dead(&lines[i + 2..]) {
                    lines.remove(i + 1);
                    changed = true;
                    continue;
                }
            }
            i += 1;
        }
    }
}

fn helper_text(h: Helper, name: &str, mi: &ModuleInfo) -> String {
    let divu = mi.helper_name(Helper::DivU16);
    let divus = mi.helper_name(Helper::DivU16Soft);
    let body = match h {
        // A * X -> A (low 16 bits) on the CPU multiplier:
        // a_lo*b_lo + ((a_lo*b_hi + a_hi*b_lo) << 8), skipping zero high
        // bytes. $4216 is valid eight cycles after the write to $4203.
        Helper::Mul16 => format!(
            "{name}:\n  sta.b $18\n  stx.b $1a\n  sep #$20\n  sta.l $004202\n  txa\n  sta.l $004203\n  lda.b $19\n  ora.b $1b\n  bne {name}_wide\n  rep #$20\n  lda.l $004216\n  rtl\n{name}_wide:\n  rep #$20\n  lda.l $004216\n  sta.b $1c\n  sep #$20\n  lda.b $1b\n  beq {name}_a\n  sta.l $004203\n  nop\n  nop\n  nop\n  nop\n  lda.l $004216\n  clc\n  adc.b $1d\n  sta.b $1d\n{name}_a:\n  lda.b $19\n  beq {name}_b\n  sta.l $004202\n  lda.b $1a\n  sta.l $004203\n  nop\n  nop\n  nop\n  nop\n  lda.l $004216\n  clc\n  adc.b $1d\n  sta.b $1d\n{name}_b:\n  rep #$20\n  lda.b $1c\n  rtl\n"
        ),
        // A * X with X below 256: the low byte first, and the high one if
        // there is something in it.
        Helper::MulWordByte => format!(
            "{name}:\n  sep #$20\n  sta.l $004202\n  txa\n  sta.l $004203\n  xba\n  bne {name}_wide\n  rep #$20\n  lda.l $004216\n  rtl\n{name}_wide:\n  sta.l $004202\n  rep #$20\n  lda.l $004216\n  sta.b $1c\n  sep #$20\n  txa\n  sta.l $004203\n  lda.b $1d\n  clc\n  adc.l $004216\n  sta.b $1d\n  rep #$20\n  lda.b $1c\n  rtl\n"
        ),
        Helper::MulU32 | Helper::MulS32 => arith::mul_wide(name, h == Helper::MulS32),
        Helper::MulWideByte(signed) => arith::mul_wide_byte(name, signed),
        Helper::MulMiddle(signed, true) => arith::mul_middle_byte(name, signed),
        Helper::MulMiddle(signed, false) => arith::mul_middle(name, signed),
        Helper::Mul16Soft => format!(
            "{name}:\n  sta.b $18\n  stx.b $1a\n  lda.w #$0000\n  ldx.b $1a\n  beq {name}_done\n{name}_loop:\n  lsr.b $1a\n  bcc {name}_skip\n  clc\n  adc.b $18\n{name}_skip:\n  asl.b $18\n  ldx.b $1a\n  bne {name}_loop\n{name}_done:\n  rtl\n"
        ),
        // A / X -> A quotient, X remainder (unsigned).
        Helper::DivU16 => arith::divu16(name),
        Helper::DivU16Soft => format!(
            "{name}:\n  sta.b $18\n  stx.b $1a\n  lda.w #$0000\n  ldx.w #$0010\n{name}_loop:\n  asl.b $18\n  rol a\n  cmp.b $1a\n  bcc {name}_skip\n  sbc.b $1a\n  inc.b $18\n{name}_skip:\n  dex\n  bne {name}_loop\n  tax\n  lda.b $18\n  rtl\n"
        ),
        // Signed: divide magnitudes, fix signs (quotient negative when the
        // signs differ, remainder takes the dividend's sign).
        Helper::DivS16 | Helper::DivS16Soft => {
            let core = if h == Helper::DivS16 { &divu } else { &divus };
            format!(
                "{name}:\n  stx.b $1e\n  pha\n  eor.b $1e\n  sta.b $1e\n  pla\n  pha\n  bpl {name}_a\n  eor.w #$ffff\n  inc a\n{name}_a:\n  pha\n  txa\n  bpl {name}_b\n  eor.w #$ffff\n  inc a\n{name}_b:\n  tax\n  pla\n  jsl {core}\n  sta.b $18\n  pla\n  bpl {name}_rpos\n  txa\n  eor.w #$ffff\n  inc a\n  tax\n{name}_rpos:\n  lda.b $1e\n  bpl {name}_qpos\n  lda.b $18\n  eor.w #$ffff\n  inc a\n  rtl\n{name}_qpos:\n  lda.b $18\n  rtl\n"
            )
        }
        Helper::JslR10 => format!("{name}:\n  jml [$1c]\n"),
        Helper::A32(code, irq) => {
            // Operands a at $18/$1a, b at $1c/$1e; result A (low), X (high).
            // Work RAM in bank $7E (a private copy for interrupt context).
            let ram = mi.work_ram(irq);
            let core = mi.helper_name(Helper::A32(1, irq));
            match code {
                0 if !irq => arith::mul32(name, &mi.helper_name(Helper::MulU32)).replace('~', &ram),
                0 => format!(
                    "{name}:\n  stz.w {ram}\n  stz.w {ram}+2\n{name}_loop:\n  lda.b $1c\n  ora.b $1e\n  beq {name}_done\n  lsr.b $1e\n  ror.b $1c\n  bcc {name}_skip\n  clc\n  lda.w {ram}\n  adc.b $18\n  sta.w {ram}\n  lda.w {ram}+2\n  adc.b $1a\n  sta.w {ram}+2\n{name}_skip:\n  asl.b $18\n  rol.b $1a\n  bra {name}_loop\n{name}_done:\n  lda.w {ram}\n  ldx.w {ram}+2\n  rtl\n"
                ),
                // Unsigned divide: quotient in $18/$1a, remainder in ram.
                1 => arith::divu32(name, !irq).replace('~', &ram),
                3 => format!("{name}:\n  jsl {core}\n  lda.w {ram}\n  ldx.w {ram}+2\n  rtl\n"),
                // Signed: magnitudes, then signs (quotient: a^b; remainder: a).
                _ => {
                    let rem = code == 4;
                    format!(
                        "{name}:\n  lda.b $1a\n  pha\n  eor.b $1e\n  pha\n  lda.b $1a\n  bpl {name}_a\n  lda.w #$0000\n  sec\n  sbc.b $18\n  sta.b $18\n  lda.w #$0000\n  sbc.b $1a\n  sta.b $1a\n{name}_a:\n  lda.b $1e\n  bpl {name}_b\n  lda.w #$0000\n  sec\n  sbc.b $1c\n  sta.b $1c\n  lda.w #$0000\n  sbc.b $1e\n  sta.b $1e\n{name}_b:\n  jsl {core}\n{pick}{sel}  bpl {name}_pos\n  lda.w #$0000\n  sec\n  sbc.b $18\n  sta.b $18\n  lda.w #$0000\n  sbc.b $1a\n  sta.b $1a\n{name}_pos:\n  lda.b $18\n  ldx.b $1a\n  rtl\n",
                        pick = if rem { format!("  lda.w {ram}\n  sta.b $18\n  lda.w {ram}+2\n  sta.b $1a\n") } else { String::new() },
                        // quotient sign on top of the stack; remainder sign below it
                        // Stack: quotient sign on top, dividend sign below.
                        sel = if rem { "  pla\n  pla\n".to_string() } else { "  pla\n  ply\n  ora.w #$0000\n".to_string() },
                    )
                }
            }
        }
    };
    format!("\n.SECTION \"{}\" SUPERFREE\n{}.ENDS\n", name, body)
}

#[cfg(test)]
mod tests;
