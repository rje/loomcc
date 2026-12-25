//! Instruction selection: IR to 65816, accumulator-centred.
//!
//! Every block starts and ends with A/X/Y 16-bit. A value lives in its home
//! (direct page, static frame) or, when forwarded, only in A between its
//! definition and its single use. The generator tracks what A, X and Y hold
//! to drop redundant loads.

use crate::alloc::*;

/// What an instruction may add to a pointer. An access that crosses the end
/// of its bank goes on in the next one, while a C pointer comes back to the
/// start: with a negative offset, or a big one (`p - 0x9000` is `p + 0x7000`),
/// the address is worked out in 16 bits first.
pub fn in_reach(offset: i64) -> bool {
    (0..0x2000).contains(&offset)
}

/// The same for a variable or table, which an index goes with: there is room
/// before it.
pub fn in_reach_of_variable(offset: i64) -> bool {
    (-0x2000..0x2000).contains(&offset)
}

/// Where an index-register value is parked for an operation that needs it in
/// memory.
const XY_SPILL: u8 = 0x18;
/// Consecutive byte arguments share one `sep`.
const BATCH8: bool = true;

/// The most frame bytes one call site saves on the hardware stack (Loom's
/// whole stack is 7,632 bytes).
const SAVE_CAP: u32 = 1024;
use crate::asm::{Expr, Line, Mode};
use crate::ModuleInfo;
use loomcc_ir::*;
use std::collections::BTreeSet;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
enum Val {
    /// Word `k` of a register's value.
    Reg(VReg, u32),
    Imm(i64),
}

/// A 16-bit source operand.
#[derive(Clone, Debug, PartialEq)]
enum Src {
    Imm(Expr),
    Dp(u8),
    Abs(Expr),
    /// The value is in A (a forwarded register).
    InA,
    /// The value lives in an index register.
    X,
    Y,
    /// A word of a folded load: read from its address in place.
    Mem(VReg, u32),
}

/// Where a block of memory is (see `block_at`).
enum Block {
    Near(Expr),
    Far(Expr),
    Through(u8, i64),
    /// So far from where a near pointer points.
    By(VReg, i64),
}

/// Where a memory access goes after address preparation.
#[derive(Clone, Debug)]
enum Spot {
    Abs(Expr),
    Long(Expr),
    AbsX(Expr),
    LongX(Expr),
    Dp(u8),
    /// `dp,x` (a slot of a frame on the hardware stack, indexed).
    DpX(u8),
    /// `[dp],y` with Y holding the base offset (word k adds 2k).
    IndY(u8),
    /// `[dp]` (single word at offset 0).
    Ind(u8),
    /// Through a near pointer in Y.
    AbsY(Expr),
    /// `(dp)`, through a near pointer in direct page.
    Near(u8),
    /// `(dp),y`
    NearY(u8),
}

/// What the registers hold at a point of the emitted code.
#[derive(Clone, Debug, Default, PartialEq)]
struct Held {
    acc: Option<Val>,
    x: Option<Val>,
    y: Option<Val>,
    flags_a: bool,
    scratch_ptr: Option<VReg>,
}

impl Held {
    fn of(a: &[Option<VReg>; 3]) -> Held {
        let [acc, x, y] = a.map(|r| r.map(|r| Val::Reg(r, 0)));
        Held { acc, x, y, flags_a: false, scratch_ptr: None }
    }

    fn has(&self, a: &[Option<VReg>; 3]) -> bool {
        let w = Held::of(a);
        (w.acc.is_none() || w.acc == self.acc) && (w.x.is_none() || w.x == self.x) && (w.y.is_none() || w.y == self.y)
    }

    /// What is true on both of two ways to a place.
    fn meet(&mut self, o: &Held) {
        fn keep<T: PartialEq>(a: &mut Option<T>, b: &Option<T>) {
            if a != b {
                *a = None;
            }
        }
        keep(&mut self.acc, &o.acc);
        keep(&mut self.x, &o.x);
        keep(&mut self.y, &o.y);
        keep(&mut self.scratch_ptr, &o.scratch_ptr);
        self.flags_a &= o.flags_a;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Helper {
    Mul16,
    /// A * X where X is a byte.
    MulWordByte,
    DivU16,
    DivS16,
    JslR10,
    /// Software versions for interrupt context (the multiplier and divider
    /// registers are not saved by the NMI handler).
    Mul16Soft,
    DivU16Soft,
    DivS16Soft,
    /// 32-bit operations (0 mul, 1 divu, 2 divs, 3 remu, 4 rems); the flag
    /// selects the copy with interrupt-private work RAM.
    A32(u8, bool),
    /// A * X, unsigned or signed, all 32 bits to A and X.
    MulU32,
    MulS32,
    /// A * X with X below 256 to A (low) and X (high); is A signed?
    MulWideByte(bool),
    /// Bits 8 to 23 of A * X to A: signed?, X below 256?
    MulMiddle(bool, bool),
}

/// What A, X and Y hold on every way into a block (by block): a loop then does
/// not load what the round before still has.
pub type Entries = std::collections::BTreeMap<usize, [Option<VReg>; 3]>;

pub struct Gen<'a> {
    pub by: Order,
    /// Asked for: each edge to such a block loads what is missing.
    pub entries: Entries,
    /// What the heads of loops load first into a register nothing else was
    /// in: worth asking for.
    pub first: Entries,
    /// A way to a block does not bring what was asked for.
    pub broken: bool,
    /// The heads of loops, and blocks where ways meet, that all ways to here
    /// came through, and which of A, X and Y are still as they were there.
    heads: Heads,
    f: &'a Func,
    al: &'a Alloc,
    mi: &'a ModuleInfo,
    pub lines: Vec<Line>,
    frame: String,
    acc: Option<Val>,
    xv: Option<Val>,
    yv: Option<Val>,
    /// N and Z reflect A.
    flags_a: bool,
    prefix: String,
    /// Where in the source the code at hand comes from.
    place: Place,
    /// By register: set in one place only.
    once: Vec<bool>,
    local: u32,
    pub helpers: BTreeSet<Helper>,
    pub errors: Vec<String>,
    /// Current block index (for fall-through decisions).
    cur_block: usize,
    /// IR block and instruction being emitted.
    cur_bi: usize,
    /// For save_range: computed at the first call that needs it.
    around: Rc<Around>,
    live_after: Option<(usize, Vec<crate::analysis::Bits>)>,
    /// Argument kinds of the call being emitted.
    call_kinds: Vec<ParamKind>,
    cur_k: usize,
    /// Emission order of blocks.
    order: Vec<usize>,
    /// The CPU's accumulator is 8-bit at this point of the emitted code.
    m8: bool,
    /// Inside an explicit 8-bit section.
    in8: bool,
    /// The function's frame is on the hardware stack with D pointing at it
    /// (the frame's size, direct-page register file included; dynframe).
    dynf: Option<u32>,
    /// Its slots may lie beyond direct-page reach (accessed through X).
    dyn_slot_x: bool,
    /// The frame's offset above D.
    dyn_base: u32,
    /// The pointer register the scratch pointer ($1c-$1f) holds a copy of.
    scratch_ptr: Option<VReg>,
    /// What the registers hold at the branches to each label so far.
    arrivals: std::collections::HashMap<String, Held>,
}

type Heads = Vec<(usize, [bool; 3])>;

/// What is true of two ways to a block.
fn both(a: Heads, b: Heads) -> Heads {
    a.into_iter().filter_map(|(h, x)| b.iter().find(|(g, _)| *g == h).map(|(_, y)| (h, std::array::from_fn(|k| x[k] && y[k])))).collect()
}

fn w(n: i64) -> Expr {
    Expr::Num(n & 0xffff)
}

/// What is alive where, the same for every attempt at a function.
pub struct Around {
    live: crate::analysis::Liveness,
    /// Whether a register lives in X, and in Y, anywhere in each block.
    busy: Vec<[bool; 2]>,
    /// See `analysis::magnitude`.
    most: Vec<u32>,
    /// See `analysis::width`.
    width: Vec<u32>,
    /// See `analysis::zero_words`.
    zero: Vec<[bool; 2]>,
}

impl Around {
    pub fn of(f: &Func, al: &Alloc) -> Around {
        let live = crate::analysis::liveness(f);
        let busy = |(b, block): (usize, &loomcc_ir::Block)| {
            let mut there: Vec<VReg> = live.live_in[b].iter().chain(live.live_out[b].iter()).map(VReg).collect();
            there.extend(block.insts.iter().flat_map(|i| i.uses().into_iter().chain(i.def())));
            there.extend(block.term.uses());
            [Home::X, Home::Y].map(|h| there.iter().any(|r| al.homes[r.0 as usize] == h))
        };
        let busy = f.blocks.iter().enumerate().map(busy).collect();
        Around { live, busy, most: crate::analysis::magnitude(f), width: crate::analysis::width(f), zero: crate::analysis::zero_words(f) }
    }
}

impl<'a> Gen<'a> {
    pub fn new(f: &'a Func, al: &'a Alloc, mi: &'a ModuleInfo, around: &Rc<Around>, prefix: String) -> Gen<'a> {
        let mut defs = vec![0u32; f.vregs.len()];
        f.blocks.iter().flat_map(|b| &b.insts).filter_map(|i| i.def()).for_each(|d| defs[d.0 as usize] += 1);
        let once = defs.iter().map(|&n| n == 1).collect();
        Gen {
            entries: Entries::new(),
            by: Order::default(),
            first: Entries::new(),
            broken: false,
            heads: vec![],
            f,
            al,
            mi,
            lines: Vec::new(),
            frame: mi.frame_symbol(&f.name),
            acc: None,
            xv: None,
            yv: None,
            flags_a: false,
            prefix,
            place: Place::default(),
            once,
            local: 0,
            helpers: BTreeSet::new(),
            errors: Vec::new(),
            cur_block: 0,
            cur_bi: 0,
            around: around.clone(),
            live_after: None,
            call_kinds: Vec::new(),
            cur_k: 0,
            order: Vec::new(),
            m8: false,
            in8: false,
            dynf: mi.funcs.get(&f.name).and_then(|i| i.dyn_frame),
            dyn_slot_x: mi.funcs.get(&f.name).is_some_and(|i| i.dyn_slot_x),
            dyn_base: mi.funcs.get(&f.name).map_or(0, |i| i.dyn_base),
            scratch_ptr: None,
            arrivals: Default::default(),
        }
    }

    fn held(&self) -> Held {
        Held { acc: self.acc.clone(), x: self.xv.clone(), y: self.yv.clone(), flags_a: self.flags_a, scratch_ptr: self.scratch_ptr }
    }

    /// Enters an explicit 8-bit accumulator section (emits `sep #$20` only
    /// when the CPU is in 16-bit mode).
    fn begin8(&mut self) {
        if !self.m8 {
            self.lines.push(Line::Inst { mnem: "sep", mode: Mode::Imm(Expr::Num(0x20)), wide_imm: false, at: self.place });
            self.m8 = true;
        }
        self.in8 = true;
    }

    /// Leaves the section; the switch back to 16-bit is emitted lazily, before
    /// the next instruction that depends on the accumulator width, a branch,
    /// a label or a call.
    fn end8(&mut self) {
        self.in8 = false;
    }

    fn ensure16(&mut self) {
        if self.m8 && !self.in8 {
            self.lines.push(Line::Inst { mnem: "rep", mode: Mode::Imm(Expr::Num(0x20)), wide_imm: false, at: self.place });
            self.m8 = false;
        }
    }

    /// Register `k` (A, X, Y) is about to be loaded from a register's home.
    fn note_load(&mut self, k: usize, v: &Option<Val>, s: &Src) {
        if let (Some(Val::Reg(r, 0)), Src::Dp(_) | Src::Abs(_), false) = (v, s, self.m8) {
            for (b, _) in self.heads.iter().filter(|(_, fresh)| fresh[k]) {
                self.first.entry(*b).or_default()[k].get_or_insert(*r);
            }
        }
    }

    fn i(&mut self, mnem: &'static str, mode: Mode) {
        for (_, fresh) in &mut self.heads {
            match mnem {
                "ldx" | "inx" | "dex" | "tax" | "tyx" | "plx" => fresh[1] = false,
                "ldy" | "iny" | "dey" | "tay" | "txy" | "ply" => fresh[2] = false,
                "jsl" | "jsr" | "mvn" | "mvp" => *fresh = [false; 3],
                "lda" | "adc" | "sbc" | "and" | "ora" | "eor" | "pla" | "txa" | "tya" | "tdc" | "tsc" | "xba" => fresh[0] = false,
                _ if matches!(mode, Mode::Acc) => fresh[0] = false,
                _ => {}
            }
        }
        // Whatever X or Y held is gone; who loads them says what they hold now.
        match mnem {
            "ldx" | "inx" | "dex" | "tax" | "tyx" | "plx" => self.xv = None,
            "ldy" | "iny" | "dey" | "tay" | "txy" | "ply" => self.yv = None,
            "lda" | "adc" | "sbc" | "and" | "ora" | "eor" | "pla" | "txa" | "tya" | "tdc" | "tsc" | "xba" => self.acc = None,
            "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" if matches!(mode, Mode::Acc) => self.acc = None,
            _ => {}
        }
        let index_only = matches!(
            mnem,
            "ldx"
                | "ldy"
                | "stx"
                | "sty"
                | "inx"
                | "iny"
                | "dex"
                | "dey"
                | "cpx"
                | "cpy"
                | "txy"
                | "tyx"
                | "clc"
                | "sec"
                | "nop"
                | "phx"
                | "phy"
                | "plx"
                | "ply"
                | "pea"
                | "pei"
        );
        if self.m8 && !self.in8 && !index_only {
            self.ensure16();
        }
        if self.in8 && !index_only {
            if let Mode::Imm(Expr::Num(n)) = mode {
                if !matches!(mnem, "sep" | "rep") {
                    self.lines.push(Line::Inst { mnem, mode: Mode::Imm(Expr::Num(n & 0xff)), wide_imm: false, at: self.place });
                    return;
                }
            }
            if let Mode::Imm(_) = mode {
                if !matches!(mnem, "sep" | "rep") {
                    self.errors.push(format!("internal: symbolic immediate for {} in 8-bit mode", mnem));
                }
            }
        }
        // N and Z stop reflecting A after an instruction that sets them from
        // something else.
        if matches!(
            mnem,
            "ldx"
                | "ldy"
                | "inx"
                | "iny"
                | "dex"
                | "dey"
                | "cpx"
                | "cpy"
                | "tax"
                | "tay"
                | "txy"
                | "tyx"
                | "plx"
                | "ply"
                | "pea"
                | "pei"
                | "cmp"
                | "bit"
                | "inc"
                | "dec"
                | "asl"
                | "lsr"
                | "rol"
                | "ror"
                | "tsb"
                | "trb"
        ) && !matches!(mode, Mode::Acc)
        {
            self.flags_a = false;
        }
        if self.scratch_ptr.is_some() {
            let writes_dp = matches!(mnem, "sta" | "stz" | "stx" | "sty" | "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" | "tsb" | "trb");
            // (Any `dp,x` write, and absolute writes to bank 0's direct
            // page, count as hits: conservative.)
            let hits = match &mode {
                Mode::Dp(d) => (SCRATCH_PTR..SCRATCH_PTR + 4).contains(d) || d + 1 == SCRATCH_PTR,
                Mode::DpX(_) => true,
                Mode::Abs(Expr::Num(a)) | Mode::Long(Expr::Num(a)) => (a & 0xffff) < 0x100,
                _ => false,
            };
            if (writes_dp && hits) || matches!(mnem, "jsl" | "jsr" | "jml" | "tcd" | "pld" | "mvn" | "mvp") {
                self.scratch_ptr = None;
            }
        }
        // A branch changes no register: they hold the same where it goes.
        if let Mode::Label(l) = &mode {
            let now = self.held();
            self.arrivals.entry(l.clone()).and_modify(|h| h.meet(&now)).or_insert(now);
        }
        self.lines.push(Line::Inst { mnem, mode, wide_imm: true, at: self.place });
    }

    fn i8(&mut self, mnem: &'static str, mode: Mode) {
        if self.m8 && !self.in8 && !matches!(mnem, "sep" | "rep") {
            self.ensure16();
        }
        if !matches!(mnem, "sep" | "rep" | "cmp") {
            self.acc = None;
        }
        self.lines.push(Line::Inst { mnem, mode, wide_imm: false, at: self.place });
    }

    fn label(&mut self, l: String) {
        if !self.in8 {
            self.ensure16();
        }
        // Control merges here: the scratch pointer may hold anything.
        self.scratch_ptr = None;
        self.lines.push(Line::Label(l));
    }

    fn fresh(&mut self) -> String {
        self.local += 1;
        format!("__{}l{}", self.prefix, self.local)
    }

    fn block_label(&self, b: BlockId) -> String {
        format!("__{}b{}", self.prefix, b.0)
    }

    fn forget(&mut self) {
        self.scratch_ptr = None;
        self.acc = None;
        self.xv = None;
        self.yv = None;
        self.flags_a = false;
    }

    fn home(&self, r: VReg) -> Home {
        self.al.homes[r.0 as usize]
    }

    fn fwd(&self, o: &Operand) -> bool {
        matches!(o, Operand::Reg(r) if self.al.forwarded[r.0 as usize])
    }

    fn frame_expr(&self, off: u32) -> Expr {
        Expr::Sym(self.frame.clone(), off as i64)
    }

    /// The addressing mode of byte `off` of this function's frame: absolute
    /// in the compiled stack, or direct page above the register file when
    /// the frame is on the hardware stack.
    fn frame_mode(&self, off: u32) -> Mode {
        match self.dynf {
            Some(_) => Mode::Dp((self.dyn_base + off) as u8),
            None => Mode::Abs(self.frame_expr(off)),
        }
    }

    fn frame_src(&self, off: u32) -> Src {
        match self.dynf {
            Some(_) => Src::Dp((self.dyn_base + off) as u8),
            None => Src::Abs(self.frame_expr(off)),
        }
    }

    /// A = the low word of the address of frame byte `off` (plus A when
    /// `add_a`, an index already in A). Bank: $7E (with a frame on the
    /// hardware stack, bank 0's low 8 KiB is the same memory).
    fn frame_addr_in_a(&mut self, off: i64, add_a: bool) {
        match self.dynf {
            Some(_) => {
                let off = self.dyn_base as i64 + off;
                if add_a {
                    self.i("sta", Mode::Dp(SCRATCH_WORD));
                    self.i("tdc", Mode::Implied);
                    self.i("clc", Mode::Implied);
                    self.i("adc", Mode::Dp(SCRATCH_WORD));
                } else {
                    self.i("tdc", Mode::Implied);
                }
                if off != 0 {
                    self.i("clc", Mode::Implied);
                    self.i("adc", Mode::Imm(w(off)));
                }
            }
            None => {
                let e = Expr::Sym(self.frame.clone(), off);
                if add_a {
                    self.i("clc", Mode::Implied);
                    self.i("adc", Mode::Imm(e));
                } else {
                    self.i("lda", Mode::Imm(e));
                }
            }
        }
        self.acc = None;
    }

    // ------------------------------------------------------------------ operands

    /// Word `k` of a long that is a known number.
    fn known(&self, o: &Operand, k: u32) -> Option<i64> {
        match o {
            Operand::Imm(v) => Some(v >> (16 * k) & 0xffff),
            Operand::Reg(r) => self.around.zero[r.0 as usize][k as usize].then_some(0),
            _ => None,
        }
    }

    /// Word `k` of an operand as a source.
    fn src(&self, o: &Operand, k: u32) -> Src {
        match o {
            Operand::Imm(v) => Src::Imm(w(v >> (16 * k))),
            Operand::Reg(r) => {
                if self.al.forwarded[r.0 as usize] {
                    return Src::InA;
                }
                if self.al.folded[r.0 as usize].is_some() {
                    return Src::Mem(*r, k);
                }
                match self.home(*r) {
                    Home::Dp(d) => Src::Dp(d + 2 * k as u8),
                    Home::Frame(off) => self.frame_src(off + 2 * k),
                    Home::X => Src::X,
                    Home::Y => Src::Y,
                    Home::None => Src::Imm(Expr::Num(0)),
                }
            }
            Operand::Global(g, off) => {
                if k == 0 {
                    Src::Imm(Expr::Sym(g.clone(), *off))
                } else {
                    Src::Imm(Expr::Bank(g.clone()))
                }
            }
            Operand::Slot(s, off) => {
                if k == 0 {
                    // (Never for a frame on the hardware stack: its slot
                    // addresses are Lea results, dynframe.)
                    Src::Imm(Expr::Sym(self.frame.clone(), self.al.slot_offsets[s.0 as usize] as i64 + off))
                } else {
                    Src::Imm(Expr::Num(0x7e))
                }
            }
        }
    }

    fn val_of(o: &Operand, k: u32) -> Option<Val> {
        match o {
            Operand::Reg(r) => Some(Val::Reg(*r, k)),
            Operand::Imm(v) => Some(Val::Imm((v >> (16 * k)) & 0xffff)),
            _ => None,
        }
    }

    fn op_src(&mut self, mnem: &'static str, s: &Src) {
        match s {
            Src::Imm(e) => self.i(mnem, Mode::Imm(e.clone())),
            Src::Dp(d) => self.i(mnem, Mode::Dp(*d)),
            Src::Abs(e) => self.i(mnem, Mode::Abs(e.clone())),
            Src::InA => self.errors.push(format!("{}: internal: {} with operand in A", self.f.name, mnem)),
            Src::Mem(r, k) => {
                let addr = self.al.folded[r.0 as usize].clone().unwrap();
                let keep = mnem != "lda";
                // A carry set up for adc/sbc must survive the address
                // preparation (which may shift): move it after.
                let carry = match self.lines.last() {
                    Some(Line::Inst { mnem: m @ ("clc" | "sec"), .. }) if matches!(mnem, "adc" | "sbc") => Some(*m),
                    _ => None,
                };
                if carry.is_some() {
                    self.lines.pop();
                }
                let p = self.place(&addr, keep);
                if let Some(c) = carry {
                    self.i(c, Mode::Implied);
                }
                self.mem_op(mnem, &p, *k);
            }
            Src::X | Src::Y => {
                // Through the scratch word.
                self.i(if *s == Src::X { "stx" } else { "sty" }, Mode::Dp(XY_SPILL));
                self.i(mnem, Mode::Dp(XY_SPILL));
            }
        }
    }

    /// A = word k of the operand.
    fn lda(&mut self, o: &Operand, k: u32) {
        let v = Self::val_of(o, k);
        if v.is_some() && self.acc == v {
            return;
        }
        let s = self.src(o, k);
        if s == Src::X || s == Src::Y {
            self.i(if s == Src::X { "txa" } else { "tya" }, Mode::Implied);
            self.acc = v;
            self.flags_a = true;
            return;
        }
        if s == Src::InA {
            // Must already be in A.
            if self.acc != v {
                self.errors.push(format!("{}: internal: forwarded value not in A", self.f.name));
            }
            return;
        }
        // A copy of X or Y is cheaper than memory.
        if v.is_some() && self.xv == v {
            self.i("txa", Mode::Implied);
        } else if v.is_some() && self.yv == v {
            self.i("tya", Mode::Implied);
        } else {
            self.note_load(0, &v, &s);
            self.op_src("lda", &s);
        }
        self.acc = v;
        self.flags_a = true;
    }

    fn ldx(&mut self, o: &Operand) {
        let v = Self::val_of(o, 0);
        if v.is_some() && self.xv == v {
            return;
        }
        let s = self.src(o, 0);
        match &s {
            Src::X => return,
            Src::Y => self.i("tyx", Mode::Implied),
            Src::InA => self.i("tax", Mode::Implied),
            Src::Mem(..) => {
                self.lda(o, 0);
                self.i("tax", Mode::Implied);
            }
            _ => {
                if v.is_some() && self.acc == v {
                    self.i("tax", Mode::Implied);
                } else {
                    self.note_load(1, &v, &s);
                    self.op_src("ldx", &s);
                }
            }
        }
        self.xv = v;
    }

    fn ldy(&mut self, o: &Operand) {
        let v = Self::val_of(o, 0);
        if v.is_some() && self.yv == v {
            return;
        }
        let s = self.src(o, 0);
        match &s {
            Src::Y => return,
            Src::X => self.i("txy", Mode::Implied),
            Src::InA => self.i("tay", Mode::Implied),
            Src::Mem(..) => {
                self.lda(o, 0);
                self.i("tay", Mode::Implied);
            }
            _ => {
                if v.is_some() && self.acc == v {
                    self.i("tay", Mode::Implied);
                } else {
                    self.note_load(2, &v, &s);
                    self.op_src("ldy", &s);
                }
            }
        }
        self.yv = v;
    }

    fn ldy_imm(&mut self, n: i64) {
        let v = Some(Val::Imm(n & 0xffff));
        if self.yv == v {
            return;
        }
        self.i("ldy", Mode::Imm(w(n)));
        self.yv = v;
    }

    /// Stores A to word k of register r's home (and notes A holds it).
    fn sta_reg(&mut self, r: VReg, k: u32) {
        if self.al.forwarded[r.0 as usize] {
            self.acc = Some(Val::Reg(r, k));
            return;
        }
        if let Some(addr) = self.al.into[r.0 as usize].clone() {
            let p = self.place(&addr, true);
            self.mem_op("sta", &p, k);
            self.acc = None;
            return;
        }
        match self.home(r) {
            Home::Dp(d) => self.i("sta", Mode::Dp(d + 2 * k as u8)),
            Home::Frame(off) => {
                let m = self.frame_mode(off + 2 * k);
                self.i("sta", m);
            }
            Home::X => self.i("tax", Mode::Implied),
            Home::Y => self.i("tay", Mode::Implied),
            Home::None => {}
        }
        // Any cached copy of the register's old value is stale.
        self.invalidate_reg(r);
        self.acc = Some(Val::Reg(r, k));
    }

    fn invalidate_reg(&mut self, r: VReg) {
        if self.scratch_ptr == Some(r) {
            self.scratch_ptr = None;
        }
        let stale = |v: &Option<Val>| matches!(v, Some(Val::Reg(x, _)) if *x == r);
        if stale(&self.acc) {
            self.acc = None;
        }
        if stale(&self.xv) {
            self.xv = None;
        }
        if stale(&self.yv) {
            self.yv = None;
        }
    }

    fn stz_reg(&mut self, r: VReg, k: u32) {
        match self.home(r) {
            Home::Dp(d) => self.i("stz", Mode::Dp(d + 2 * k as u8)),
            Home::Frame(off) => {
                let m = self.frame_mode(off + 2 * k);
                self.i("stz", m);
            }
            Home::X => self.i("ldx", Mode::Imm(w(0))),
            Home::Y => self.i("ldy", Mode::Imm(w(0))),
            Home::None => {}
        }
        self.invalidate_reg(r);
    }

    fn stx_reg(&mut self, r: VReg, k: u32) {
        match self.home(r) {
            Home::Dp(d) => self.i("stx", Mode::Dp(d + 2 * k as u8)),
            Home::Frame(off) => {
                let m = self.frame_mode(off + 2 * k);
                self.i("stx", m);
            }
            Home::X => {}
            Home::Y => self.i("txy", Mode::Implied),
            Home::None => {}
        }
        self.invalidate_reg(r);
    }

    fn width(&self, t: IrTy) -> u32 {
        match t {
            IrTy::I8 | IrTy::I16 => 1,
            _ => 2,
        }
    }

    // ------------------------------------------------------------------ function

    pub fn gen_function(&mut self, abi_entry: bool) {
        let f = self.f;
        // Block order: as numbered, skipping unreachable blocks.
        let reach = reachable(f);
        self.order = layout(f, &reach, self.by);
        let mi = self.mi;
        let info = mi.funcs.get(&f.name).expect("function info");
        if let Some(size) = self.dynf {
            if abi_entry {
                self.label(f.name.clone());
                self.nmi_entry();
                self.clear_bss();
                self.dyn_abi_entry(&info.body_label);
            }
            self.label(info.body_label.clone());
            self.dyn_prologue(size);
        } else {
            if abi_entry {
                self.label(f.name.clone());
                self.nmi_entry();
                self.clear_bss();
                self.abi_prologue();
            }
            self.label(info.body_label.clone());
        }
        self.forget();
        let order = self.order.clone();
        let mut place = vec![usize::MAX; f.blocks.len()];
        for (pos, &b) in order.iter().enumerate() {
            place[b] = pos;
        }
        let preds = f.preds();
        let mut ends = std::collections::HashMap::new();
        for (pos, &b) in order.iter().enumerate() {
            self.cur_block = pos;
            // The registers on every way here, if all of them are emitted.
            // (Jump tables do not name their labels in a branch.)
            let known = b != 0
                && preds[b].iter().map(|p| p.0 as usize).filter(|&p| reach[p]).all(|p| place[p] < pos && !matches!(f.blocks[p].term, Term::Switch { .. }));
            let mut held = None;
            let asked = self.entries.get(&b).copied();
            // The head of a loop, or where ways meet, if all of them name it.
            let ways = || preds[b].iter().map(|p| p.0 as usize).filter(|&p| reach[p]);
            let head = b != 0 && (!known || ways().count() > 1) && ways().all(|p| !matches!(f.blocks[p].term, Term::Switch { .. }));
            if known || asked.is_some() {
                held = self.arrivals.remove(&self.block_label(BlockId(b as u32)));
                let falls = !matches!(self.lines.last(), Some(Line::Data(..))) && !self.lines.last().is_some_and(crate::is_transfer);
                if falls {
                    let now = self.held();
                    match &mut held {
                        Some(h) => h.meet(&now),
                        None => held = Some(now),
                    }
                }
            }
            if b != 0 || abi_entry {
                self.label(self.block_label(BlockId(b as u32)));
            } else {
                self.label(self.block_label(BlockId(0)));
            }
            let mut held = held.unwrap_or_default();
            if let Some(a) = asked {
                self.broken |= !head || !held.has(&a);
                if !known {
                    held = Held::of(&a);
                }
            }
            (self.acc, self.xv, self.yv) = (held.acc, held.x, held.y);
            (self.flags_a, self.scratch_ptr) = (held.flags_a, held.scratch_ptr);
            let block = &f.blocks[b];
            // (A block that is only reached from a head goes on with it.)
            self.heads = match known {
                true => ways().map(|p| ends.get(&p).cloned().unwrap_or_default()).reduce(both).unwrap_or_default(),
                false => vec![],
            };
            if head {
                self.heads.push((b, [true; 3]));
            }
            self.cur_bi = b;
            self.place = block.insts.iter().map(|i| self.place_of(i)).find(|p| p.get().is_some()).unwrap_or(block.place).or(self.place);
            for (k, inst) in block.insts.iter().enumerate() {
                self.cur_k = k;
                if k > 0 && self.other_half(k - 1).is_some() {
                    continue;
                }
                self.place = self.place_of(inst).or(self.place);
                self.gen_inst(inst);
            }
            let before = self.errors.len();
            self.place = block.place.or(self.place);
            self.bring(&block.term);
            self.gen_term(&block.term);
            ends.insert(b, self.heads.clone());
            if self.errors.len() > before {
                let t = print_term(&block.term);
                if let Some(e) = self.errors.last_mut() {
                    e.push_str(&format!(" (at `{}`)", t));
                }
            }
        }
        // The ways back to the heads of loops.
        for (b, a) in &self.entries {
            let label = self.block_label(BlockId(*b as u32));
            self.broken |= self.arrivals.get(&label).is_some_and(|h| !h.has(a));
        }
    }

    /// One division gives the quotient and the remainder: where instruction `k`
    /// of the block wants one and the next the other, what the next defines.
    fn other_half(&self, k: usize) -> Option<VReg> {
        let insts = &self.f.blocks[self.cur_bi].insts;
        let (Inst::Bin { op, dst, a, b }, Inst::Bin { op: op2, dst: dst2, a: a2, b: b2 }) = (&insts[k], insts.get(k + 1)?) else { return None };
        let fits = match (op, op2, self.f.ty(*dst)) {
            (BinOp::DivU, BinOp::RemU, _) | (BinOp::RemU, BinOp::DivU, _) => true,
            (BinOp::DivS, BinOp::RemS, t) | (BinOp::RemS, BinOp::DivS, t) => t != IrTy::I32,
            _ => false,
        };
        let same = (a, b, self.f.ty(*dst)) == (a2, b2, self.f.ty(*dst2)) && ![a, b].contains(&&Operand::Reg(*dst));
        let helper = b.imm().is_none_or(|k| ![k & 0xffff, self.f.ty(*dst).zext(k)].iter().any(|k| k.count_ones() == 1));
        // (A third one starts with the second.)
        (fits && same && helper && dst != dst2 && (k == 0 || self.other_half(k - 1).is_none())).then_some(*dst2)
    }

    /// Whether no register lives in X (or Y) anywhere in this block.
    fn index_free(&self, h: Home) -> bool {
        !self.around.busy[self.cur_bi][(h == Home::Y) as usize]
    }

    /// Loads what the blocks that follow want to find in A, X and Y.
    fn bring(&mut self, t: &Term) {
        let mut want = [None; 3];
        for e in t.succs().iter().filter_map(|s| self.entries.get(&(s.0 as usize))) {
            want = std::array::from_fn(|k| want[k].or(e[k]));
        }
        let has = |v: &Option<Val>, r: VReg| *v == Some(Val::Reg(r, 0));
        // An index register that has a home in it is not free here.
        let mut in_use = t.uses();
        let around = self.around.clone();
        let lv = &around.live;
        for s in t.succs() {
            in_use.extend(lv.live_in[s.0 as usize].iter().map(VReg));
        }
        let taken = |g: &Self, h: Home| in_use.iter().any(|r| g.home(*r) == h);
        if let Some(r) = want[1].filter(|r| !has(&self.xv, *r)) {
            if taken(self, Home::X) {
                self.broken = true;
            } else {
                self.ldx(&Operand::Reg(r));
            }
        }
        if let Some(r) = want[2].filter(|r| !has(&self.yv, *r)) {
            if taken(self, Home::Y) {
                self.broken = true;
            } else {
                self.ldy(&Operand::Reg(r));
            }
        }
        // (A is where a comparison works.)
        if let (Some(r), Term::Jmp(_)) = (want[0].filter(|r| !has(&self.acc, *r)), t) {
            self.lda(&Operand::Reg(r), 0);
        }
    }

    /// In the program's entry function: zeroes the module's `.bss`.
    fn clear_bss(&mut self) {
        let mi = self.mi;
        let Some((_, first, bytes)) = mi.clear_bss.as_ref().filter(|(entry, ..)| *entry == self.f.name) else { return };
        let top = format!("lcc_clear_{}", mi.tag);
        self.i("ldx", Mode::Imm(w(0)));
        self.label(top.clone());
        self.i("stz", Mode::AbsX(Expr::Sym(first.clone(), 0)));
        self.i("inx", Mode::Implied);
        self.i("inx", Mode::Implied);
        self.i("cpx", Mode::Imm(w(*bytes as i64)));
        self.i("bcc", Mode::Label(top));
        self.forget();
    }

    /// Assembly calls this function in an interrupt too: go on to the
    /// interrupt's copy then. PVSnesLib runs the handler with a direct page
    /// of its own, and it is 0 everywhere else at a call.
    fn nmi_entry(&mut self) {
        if !self.mi.nmi_entries.contains(&self.f.name) {
            return;
        }
        let main = format!("{}_main", self.mi.funcs[&self.f.name].body_label);
        self.i("tdc", Mode::Implied);
        self.i("beq", Mode::Label(main.clone()));
        self.i("jml", Mode::Long(Expr::Sym(format!("{}{}", self.f.name, crate::NMI_COPY), 0)));
        self.label(main);
        self.forget();
    }

    fn next_block(&self) -> Option<BlockId> {
        self.order.get(self.cur_block + 1).map(|&b| BlockId(b as u32))
    }

    /// The 816-tcc ABI entry of a function with a stack frame: the
    /// arguments are already in the body's layout, one return address too
    /// low; copy them under a new call to the body, then put the result
    /// where 816-tcc callers read it.
    fn dyn_abi_entry(&mut self, body: &str) {
        let n = crate::dynframe::arg_bytes(&self.f.params, self.f.sret_reg.is_some());
        let n2 = (n + 1) & !1;
        if n2 > 0 && 4 + n2 - 2 > 255 {
            self.errors.push(format!("{} bytes of arguments: too many for a recursive function's 816-tcc entry", n));
        }
        for _ in 0..n2 / 2 {
            // Each push moves the next word up to the same offset.
            self.i("lda", Mode::Sr((4 + n2 - 2) as u8));
            self.i("pha", Mode::Implied);
        }
        self.i("jsl", Mode::Label(body.to_string()));
        let ret = self.f.ret;
        self.pop_args(n2, ret.is_some());
        if let Some(t) = ret {
            self.i("sta", Mode::Dp(0));
            if self.width(t) == 2 {
                self.i("stx", Mode::Dp(if t == IrTy::I32 { 4 } else { 2 }));
            }
        }
        self.i("rtl", Mode::Implied);
        self.forget();
    }

    /// Entry of a function with a stack frame: save the caller's D, carve
    /// the frame, point D at it, and move the arguments (above the saved D
    /// and the return address) into their homes.
    fn dyn_prologue(&mut self, size: u32) {
        self.i("phd", Mode::Implied);
        self.i("tsc", Mode::Implied);
        self.i("sec", Mode::Implied);
        self.i("sbc", Mode::Imm(w(size as i64)));
        self.i("tcs", Mode::Implied);
        self.i("inc", Mode::Acc);
        self.i("tcd", Mode::Implied);
        self.acc = None;
        let base = size + 5;
        // An argument out of direct-page reach is read with `0,x`.
        let read = |g: &mut Self, off: u32| {
            let d = base + off;
            if d + 2 <= 256 {
                g.i("lda", Mode::Dp(d as u8));
            } else {
                g.i("ldx", Mode::Imm(w(d as i64)));
                g.i("lda", Mode::DpX(0));
            }
        };
        let store_frame = |g: &mut Self, off: u32| {
            let d = g.dyn_base + off;
            if d + 2 <= 256 {
                g.i("sta", Mode::Dp(d as u8));
            } else {
                g.i("ldx", Mode::Imm(w(d as i64)));
                g.i("sta", Mode::DpX(0));
            }
        };
        // (offset, home, words, 8-bit), index-register homes last: reads
        // may use X. An 8-bit argument is one stack byte: masked here, so
        // the body can count on a zero high byte (clean8_ext).
        let mut scalars: Vec<(u32, Home, u32, bool)> = Vec::new();
        let mut so = 0u32;
        if let Some(r) = self.f.sret_reg {
            scalars.push((0, self.home(r), 2, false));
            so += 4;
        }
        for (pi, p) in self.f.params.iter().enumerate() {
            let po = self.al.param_offsets[pi];
            match p {
                ParamKind::Scalar(t) => {
                    let n = match t {
                        IrTy::I8 => 1,
                        IrTy::I16 => 2,
                        _ => 4,
                    };
                    let h = self.f.param_regs[pi].map(|r| self.home(r)).unwrap_or(Home::None);
                    if h != Home::None {
                        scalars.push((so, h, self.width(*t), *t == IrTy::I8));
                    }
                    so += n;
                }
                ParamKind::Aggregate(n) => {
                    let mut k = 0;
                    while k < *n {
                        read(self, so + k);
                        store_frame(self, po + k);
                        k += 2;
                    }
                    so += n;
                }
            }
        }
        scalars.sort_by_key(|(_, h, _, _)| match h {
            Home::Y => 1,
            Home::X => 2,
            _ => 0,
        });
        for (off, h, words, byte) in scalars {
            for k in 0..words {
                read(self, off + 2 * k);
                if byte {
                    self.i("and", Mode::Imm(w(0xff)));
                }
                self.a_to_home(h, k);
            }
        }
        self.xv = None;
    }

    /// 816-tcc ABI entry: stack arguments into the parameter slots.
    fn abi_prologue(&mut self) {
        // Arguments start at 4,s. Stack-relative offsets are 8 bits: when
        // the argument area reaches past 255, read it through a long pointer
        // to the stack instead ($1c: S, bank 0).
        let mut total = if self.f.sret_reg.is_some() { 4 } else { 0 };
        for p in &self.f.params {
            total += match p {
                ParamKind::Scalar(IrTy::I8) => 1,
                ParamKind::Scalar(IrTy::I16) => 2,
                ParamKind::Scalar(_) => 4,
                ParamKind::Aggregate(n) => *n,
            };
        }
        let far = 4 + total + 1 > 255;
        if far {
            self.i("tsc", Mode::Implied);
            self.i("sta", Mode::Dp(SCRATCH_PTR));
            self.i("stz", Mode::Dp(SCRATCH_PTR + 2));
        }
        let read = |g: &mut Self, off: u32| {
            if far {
                g.i("ldy", Mode::Imm(w(off as i64)));
                g.i("lda", Mode::DpIndLongY(SCRATCH_PTR));
            } else {
                g.i("lda", Mode::Sr(off as u8));
            }
        };
        let mut so = 4u32;
        if let Some(r) = self.f.sret_reg {
            let h = self.home(r);
            for k in 0..2 {
                read(self, so + 2 * k);
                self.a_to_home(h, k);
            }
            so += 4;
        }
        for (pi, p) in self.f.params.iter().enumerate() {
            let po = self.al.param_offsets[pi];
            if self.f.variadic && pi + 1 == self.f.params.len() {
                // The variable arguments follow the named ones; the stack is
                // in bank 0.
                let h = self.f.param_regs[pi].map(|r| self.home(r)).unwrap_or(Home::None);
                if h != Home::None {
                    self.i("tsc", Mode::Implied);
                    self.i("clc", Mode::Implied);
                    self.i("adc", Mode::Imm(w(so as i64)));
                    self.a_to_home(h, 0);
                    self.i("lda", Mode::Imm(w(0)));
                    self.a_to_home(h, 1);
                }
                break;
            }
            match p {
                ParamKind::Scalar(t) => {
                    let n = match t {
                        IrTy::I8 => 1,
                        IrTy::I16 => 2,
                        _ => 4,
                    };
                    let h = self.f.param_regs[pi].map(|r| self.home(r)).unwrap_or(Home::None);
                    for k in 0..self.width(*t) {
                        if h == Home::None {
                            break;
                        }
                        // An 8-bit argument is one stack byte; reading a word
                        // picks up a harmless neighbour byte.
                        read(self, so + 2 * k);
                        self.a_to_home(h, k);
                    }
                    so += n;
                }
                ParamKind::Aggregate(n) => {
                    let mut k = 0;
                    while k < *n {
                        read(self, so + k);
                        let m = self.frame_mode(po + k);
                        self.i("sta", m);
                        k += 2;
                    }
                    so += n;
                }
            }
        }
        if far {
            self.yv = None;
        }
    }

    /// Stores A into word k of a home in this function's frame/DP/X/Y.
    fn a_to_home(&mut self, h: Home, k: u32) {
        match h {
            Home::Dp(d) => self.i("sta", Mode::Dp(d + 2 * k as u8)),
            Home::Frame(o) => {
                let m = self.frame_mode(o + 2 * k);
                self.i("sta", m);
            }
            Home::X => self.i("tax", Mode::Implied),
            Home::Y => self.i("tay", Mode::Implied),
            Home::None => {}
        }
    }

    // ------------------------------------------------------------------ instructions

    /// Where an instruction comes from: a register that is set more than once
    /// does not know.
    fn place_of(&self, i: &Inst) -> Place {
        let of = |d: VReg| if self.once[d.0 as usize] { self.f.places[d.0 as usize] } else { Place::default() };
        i.place().or(i.def().map(of).unwrap_or_default())
    }

    fn gen_inst(&mut self, inst: &Inst) {
        let before = self.errors.len();
        // The scratch pointer's copy of a register this instruction
        // redefines is stale (whichever way the new value reaches its home).
        let def = inst.def();
        if def.is_some() && self.scratch_ptr == def {
            self.scratch_ptr = None;
        }
        self.gen_inst_inner(inst);
        if def.is_some() && self.scratch_ptr == def {
            self.scratch_ptr = None;
        }
        if self.errors.len() > before {
            let t = print_inst(self.f, inst);
            if let Some(e) = self.errors.last_mut() {
                e.push_str(&format!(" (at `{}`)", t));
            }
        }
    }

    fn gen_inst_inner(&mut self, inst: &Inst) {
        match inst {
            Inst::Mov { dst, src } => {
                if Some(Val::Reg(*dst, 0)) == Self::val_of(src, 0) {
                    return;
                }
                if let Operand::Reg(s) = src {
                    let same = self.home(*s) == self.home(*dst)
                        && self.home(*dst) != Home::None
                        && !self.al.forwarded[s.0 as usize]
                        && !self.al.forwarded[dst.0 as usize];
                    if same {
                        // Same home: only the caches change.
                        self.invalidate_reg(*dst);
                        return;
                    }
                }
                if self.al.homes[dst.0 as usize] == Home::None && !self.al.forwarded[dst.0 as usize] {
                    return; // dead
                }
                let t = self.f.ty(*dst);
                if matches!(self.home(*dst), Home::X | Home::Y) && !self.fwd(src) {
                    match self.src(src, 0) {
                        Src::Imm(e) | Src::Abs(e) => {
                            let m = if self.home(*dst) == Home::X { "ldx" } else { "ldy" };
                            match self.src(src, 0) {
                                Src::Imm(_) => self.i(m, Mode::Imm(e)),
                                _ => self.i(m, Mode::Abs(e)),
                            }
                            self.invalidate_reg(*dst);
                            return;
                        }
                        Src::Dp(d) => {
                            let m = if self.home(*dst) == Home::X { "ldx" } else { "ldy" };
                            self.i(m, Mode::Dp(d));
                            self.invalidate_reg(*dst);
                            return;
                        }
                        _ => {}
                    }
                }
                if let (Src::X | Src::Y, Home::Dp(d)) = (self.src(src, 0), self.home(*dst)) {
                    let m = if self.src(src, 0) == Src::X { "stx" } else { "sty" };
                    self.i(m, Mode::Dp(d));
                    self.invalidate_reg(*dst);
                    return;
                }
                for k in 0..self.width(t) {
                    if self.src(src, k) == Src::Imm(Expr::Num(0)) && !self.al.forwarded[dst.0 as usize] && self.home(*dst) != Home::None {
                        self.stz_reg(*dst, k);
                        continue;
                    }
                    self.lda(src, k);
                    self.sta_reg(*dst, k);
                }
            }
            Inst::Bin { op, dst, a, b } => self.gen_bin(*op, *dst, a, b),
            Inst::Un { op, dst, a } => {
                let t = self.f.ty(*dst);
                if self.dead(*dst) {
                    return;
                }
                if self.width(t) == 1 {
                    self.lda(a, 0);
                    self.i("eor", Mode::Imm(w(0xffff)));
                    if *op == UnOp::Neg {
                        self.i("inc", Mode::Acc);
                    }
                    self.acc = None;
                    self.sta_reg(*dst, 0);
                } else {
                    // Two words.
                    if *op == UnOp::Neg {
                        self.i("sec", Mode::Implied);
                        self.i("lda", Mode::Imm(w(0)));
                        let s = self.src(a, 0);
                        self.op_src("sbc", &s);
                        self.acc = None;
                        self.sta_reg(*dst, 0);
                        self.i("lda", Mode::Imm(w(0)));
                        let s = self.src(a, 1);
                        self.op_src("sbc", &s);
                        self.acc = None;
                        self.sta_reg(*dst, 1);
                    } else {
                        for k in 0..2 {
                            self.lda(a, k);
                            self.i("eor", Mode::Imm(w(0xffff)));
                            self.acc = None;
                            self.sta_reg(*dst, k);
                        }
                    }
                }
            }
            Inst::MulWide { signed, dst, a, b } => self.gen_mul_wide(*signed, *dst, a, b),
            Inst::AddWord { minus, signed, dst, a, b } => self.gen_add_word(*minus, *signed, *dst, a, b),
            Inst::Cmp { cc, ty, dst, a, b } => {
                if self.dead(*dst) {
                    return;
                }
                // Branch-free forms: the carry of a compare is the answer.
                let narrow = matches!(ty, IrTy::I16) || (*ty == IrTy::I8 && (b.imm().is_some() || self.is_clean8(b)));
                let bzero = b.imm().map(|v| v & 0xffff) == Some(0);
                if narrow && !self.fwd(b) && (matches!(cc, Cond::Eq | Cond::Ne) && bzero || matches!(cc, Cond::LtU | Cond::GeU)) {
                    let clean = *ty == IrTy::I16 || self.is_clean8(a);
                    self.lda(a, 0);
                    if !clean {
                        self.extend8(false);
                    }
                    let small = *ty == IrTy::I8
                        || self.is_clean8(a)
                        || matches!(self.lines.last(), Some(Line::Inst { mnem: "and", mode: Mode::Imm(Expr::Num(k)), .. }) if (0..=0x8000).contains(k));
                    if bzero && *cc == Cond::Eq && small {
                        // Only from zero does the step down reach the sign.
                        self.i("dec", Mode::Acc);
                        self.i("asl", Mode::Acc);
                    } else if bzero && matches!(cc, Cond::Eq | Cond::Ne) {
                        self.i("cmp", Mode::Imm(w(1)));
                    } else {
                        let sb = self.src(b, 0);
                        self.op_src("cmp", &sb);
                    }
                    // C = (a >= b) unsigned; for `!= 0`, C = (a >= 1).
                    self.i("lda", Mode::Imm(w(0)));
                    self.i("rol", Mode::Acc);
                    if *cc == Cond::Eq && !small || *cc == Cond::LtU {
                        self.i("eor", Mode::Imm(w(1)));
                    }
                    self.acc = None;
                    self.flags_a = true;
                    let t = self.f.ty(*dst);
                    self.sta_reg(*dst, 0);
                    if self.width(t) == 2 {
                        self.stz_reg(*dst, 1);
                    }
                    return;
                }
                // The sign is an answer as well.
                if matches!(cc, Cond::LtS | Cond::GeS) && bzero && matches!(ty, IrTy::I8 | IrTy::I16) {
                    self.lda(a, 0);
                    if *ty == IrTy::I8 {
                        self.i("xba", Mode::Implied);
                    }
                    self.i("asl", Mode::Acc);
                    self.i("lda", Mode::Imm(w(0)));
                    self.i("rol", Mode::Acc);
                    if *cc == Cond::GeS {
                        self.i("eor", Mode::Imm(w(1)));
                    }
                    self.acc = None;
                    self.flags_a = true;
                    self.sta_reg(*dst, 0);
                    return;
                }
                let (lt, lf, end) = (self.fresh(), self.fresh(), self.fresh());
                self.cond_branch(*cc, *ty, a, b, &lt, &lf);
                self.label(lf.clone());
                self.i("lda", Mode::Imm(w(0)));
                self.i("bra", Mode::Label(end.clone()));
                self.label(lt);
                self.i("lda", Mode::Imm(w(1)));
                self.label(end);
                self.forget();
                self.flags_a = true;
                let t = self.f.ty(*dst);
                self.sta_reg(*dst, 0);
                if self.width(t) == 2 {
                    self.stz_reg(*dst, 1);
                }
            }
            Inst::Conv { kind, dst, src, from } => self.gen_conv(*kind, *dst, src, *from),
            Inst::Load { dst, addr, volatile } => {
                let t = self.f.ty(*dst);
                if (self.dead(*dst) && !*volatile) || self.al.folded[dst.0 as usize].is_some() {
                    return;
                }
                let place = self.place(addr, false);
                // A byte that only goes on to memory needs no 16-bit mode.
                let passes = || match self.f.blocks[self.cur_bi].insts.get(self.cur_k + 1) {
                    Some(Inst::Store { src, ty: IrTy::I8, .. }) => *src == Operand::Reg(*dst) && self.fwd(src),
                    _ => false,
                };
                if t == IrTy::I8 && (*volatile || passes()) {
                    self.begin8();
                    self.mem_op("lda", &place, 0);
                    self.end8();
                    self.acc = None;
                    self.flags_a = false;
                    self.sta_reg(*dst, 0);
                    return;
                }
                let overlap = match (&addr.base, self.home(*dst)) {
                    (Base::Reg(p), Home::Dp(d)) => self.home(*p) == Home::Dp(d) && !self.is_near(*p),
                    _ => false,
                };
                if overlap && self.width(t) == 2 {
                    // dst = *dst: read both words before writing.
                    self.mem_op("lda", &place, 1);
                    self.i("tax", Mode::Implied);
                    let p0 = self.place(addr, false);
                    self.mem_op("lda", &p0, 0);
                    self.acc = None;
                    self.sta_reg(*dst, 0);
                    self.stx_reg(*dst, 1);
                    self.xv = None;
                    return;
                }
                for k in 0..self.width(t) {
                    self.mem_op("lda", &place, k);
                    self.acc = None;
                    self.flags_a = true;
                    self.sta_reg(*dst, k);
                }
            }
            Inst::Store { addr, src, ty, volatile } => self.gen_store(addr, src, *ty, *volatile),
            Inst::Lea { dst, addr } => {
                if self.dead(*dst) {
                    return;
                }
                self.gen_lea_into(addr, *dst);
            }
            Inst::Call { dst, callee, args, arg_tys, arg_kinds, sret, .. } => {
                self.call_kinds = arg_kinds.clone();
                self.gen_call(*dst, callee, args, arg_tys, sret.as_ref())
            }
            Inst::Memcpy { dst, src, size } => self.gen_memcpy(dst, src, *size),
            Inst::Memset { dst, val, size } => self.gen_memset(dst, *val, *size),
        }
    }

    /// An 8-bit value whose 16-bit home has a zero high byte.
    fn is_clean8(&self, o: &Operand) -> bool {
        match o {
            Operand::Reg(r) => self.al.clean8[r.0 as usize],
            Operand::Imm(v) => (v & 0xffff) < 0x100,
            _ => false,
        }
    }

    fn dead(&self, r: VReg) -> bool {
        self.al.uses[r.0 as usize] == 0
    }

    // ------------------------------------------------------------------ arithmetic

    fn gen_bin(&mut self, op: BinOp, dst: VReg, a: &Operand, b: &Operand) {
        let t = self.f.ty(dst);
        if self.dead(dst) {
            return;
        }
        if t == IrTy::Ptr {
            // Pointer arithmetic: the low word only; the bank is copied.
            let (pa, pb) = (a, b);
            self.lda(pa, 0);
            match op {
                BinOp::Add => {
                    self.i("clc", Mode::Implied);
                    let s = self.src(pb, 0);
                    self.op_src("adc", &s);
                }
                BinOp::Sub => {
                    self.i("sec", Mode::Implied);
                    let s = self.src(pb, 0);
                    self.op_src("sbc", &s);
                }
                _ => self.errors.push(format!("{}: unsupported pointer operation {:?}", self.f.name, op)),
            }
            self.acc = None;
            self.sta_reg(dst, 0);
            let same_home = matches!(pa, Operand::Reg(r) if self.home(*r) == self.home(dst) && self.home(dst) != Home::None);
            if !same_home {
                self.lda(pa, 1);
                self.sta_reg(dst, 1);
            }
            return;
        }
        if t == IrTy::I32 {
            return self.gen_bin32(op, dst, a, b);
        }
        let narrow = t == IrTy::I8;
        // v = v +/- small constant with v in X or Y: inx/iny, dex/dey.
        if let (Home::X | Home::Y, Operand::Reg(x), Some(k)) = (self.home(dst), a, b.imm()) {
            if *x == dst && matches!(op, BinOp::Add | BinOp::Sub) {
                let k = k & 0xffff;
                let delta: i64 = if op == BinOp::Add {
                    if k >= 0x8000 {
                        k - 0x10000
                    } else {
                        k
                    }
                } else if k >= 0x8000 {
                    0x10000 - k
                } else {
                    -k
                };
                if delta.abs() <= 3 {
                    let xr = self.home(dst) == Home::X;
                    let m = match (xr, delta > 0) {
                        (true, true) => "inx",
                        (true, false) => "dex",
                        (false, true) => "iny",
                        (false, false) => "dey",
                    };
                    for _ in 0..delta.abs() {
                        self.i(m, Mode::Implied);
                    }
                    self.invalidate_reg(dst);
                    return;
                }
            }
        }
        // The same with a copy in X or Y, when the next round of a loop wants
        // it there.
        if let (Home::Dp(_) | Home::Frame(_), Operand::Reg(x), Some(k), BinOp::Add | BinOp::Sub) = (self.home(dst), a, b.imm(), op) {
            let k = if narrow { k as i8 as i64 } else { k as i16 as i64 };
            let delta = if op == BinOp::Add { k } else { -k };
            let held = Some(Val::Reg(dst, 0));
            let wanted = |g: &Self, k: usize| {
                let next = g.f.blocks[g.cur_bi].term.succs();
                next.iter().any(|s| g.entries.get(&(s.0 as usize)).is_some_and(|e| e[k] == Some(dst)))
            };
            let in_x = self.xv == held || wanted(self, 1) && self.index_free(Home::X);
            let in_y = self.yv == held || wanted(self, 2) && self.index_free(Home::Y);
            if *x == dst && self.acc != held && delta != 0 && delta.abs() <= 2 && (in_x || in_y) {
                if in_x {
                    self.ldx(a);
                } else {
                    self.ldy(a);
                }
                let m = match (in_x, delta > 0) {
                    (true, true) => "inx",
                    (true, false) => "dex",
                    (false, true) => "iny",
                    (false, false) => "dey",
                };
                for _ in 0..delta.abs() {
                    self.i(m, Mode::Implied);
                }
                let to = match self.home(dst) {
                    Home::Frame(off) => self.frame_mode(off),
                    Home::Dp(d) => Mode::Dp(d),
                    _ => unreachable!(),
                };
                self.i(if in_x { "stx" } else { "sty" }, to);
                self.invalidate_reg(dst);
                *(if in_x { &mut self.xv } else { &mut self.yv }) = held;
                return;
            }
        }
        let (mut a, mut b) = (a.clone(), b.clone());
        if self.fwd(&b) && !self.fwd(&a) && op.commutative() {
            std::mem::swap(&mut a, &mut b);
        }
        // Constant on the left of a commutative op goes right.
        if matches!(a, Operand::Imm(_)) && !matches!(b, Operand::Imm(_)) && op.commutative() && !self.fwd(&a) {
            std::mem::swap(&mut a, &mut b);
        }
        // `x & table[i]` with x in memory: the load first, as its index needs A.
        if let (true, Src::Mem(r, _), Src::Dp(_) | Src::Abs(_)) = (op.commutative(), self.src(&b, 0), self.src(&a, 0)) {
            let addr = self.al.folded[r.0 as usize].clone().unwrap();
            if (self.acc.is_none() || self.acc != Self::val_of(&a, 0)) && self.place_needs_a(&addr) {
                std::mem::swap(&mut a, &mut b);
            }
        }
        match op {
            BinOp::Add | BinOp::And | BinOp::Or | BinOp::Xor => {
                if self.fwd(&b) {
                    // Both forwarded cannot happen; b in A.
                    self.errors.push(format!("{}: internal: operand order", self.f.name));
                }
                // Operand already in X/Y with the other in A? Keep simple.
                self.lda(&a, 0);
                let bi = b.imm();
                match (op, bi) {
                    (BinOp::Add, Some(0)) | (BinOp::Or, Some(0)) | (BinOp::Xor, Some(0)) => {}
                    (BinOp::Add, Some(1)) => self.i("inc", Mode::Acc),
                    (BinOp::Add, Some(2)) => {
                        self.i("inc", Mode::Acc);
                        self.i("inc", Mode::Acc);
                    }
                    (BinOp::Add, Some(v)) if (v & 0xffff) == 0xffff => self.i("dec", Mode::Acc),
                    (BinOp::Add, Some(v)) if (v & 0xffff) == 0xfffe => {
                        self.i("dec", Mode::Acc);
                        self.i("dec", Mode::Acc);
                    }
                    (BinOp::And, Some(v)) if (v & 0xffff) == 0xffff => {}
                    (BinOp::Add, _) => {
                        self.i("clc", Mode::Implied);
                        let s = self.src(&b, 0);
                        self.op_src("adc", &s);
                    }
                    (BinOp::And, _) => {
                        let s = self.src(&b, 0);
                        self.op_src("and", &s);
                    }
                    (BinOp::Or, _) => {
                        let s = self.src(&b, 0);
                        self.op_src("ora", &s);
                    }
                    _ => {
                        let s = self.src(&b, 0);
                        self.op_src("eor", &s);
                    }
                }
            }
            BinOp::Sub => {
                if self.fwd(&b) {
                    // a - b = ~b + 1 + a
                    self.i("eor", Mode::Imm(w(0xffff)));
                    if let Some(k @ -1..=1) = a.imm().map(|v| v as i16) {
                        self.add_const(k as i64 + 1);
                        return self.sta_reg(dst, 0);
                    }
                    self.i("sec", Mode::Implied);
                    let s = self.src(&a, 0);
                    self.op_src("adc", &s);
                } else {
                    self.lda(&a, 0);
                    match b.imm().map(|v| v & 0xffff) {
                        Some(0) => {}
                        Some(1) => self.i("dec", Mode::Acc),
                        Some(2) => {
                            self.i("dec", Mode::Acc);
                            self.i("dec", Mode::Acc);
                        }
                        Some(0xffff) => self.i("inc", Mode::Acc),
                        _ => {
                            self.i("sec", Mode::Implied);
                            let s = self.src(&b, 0);
                            self.op_src("sbc", &s);
                        }
                    }
                }
            }
            BinOp::Shl | BinOp::ShrU | BinOp::ShrS => {
                if let Some(n) = b.imm() {
                    self.lda(&a, 0);
                    if narrow && op != BinOp::Shl {
                        self.extend8(op == BinOp::ShrS);
                    }
                    self.shift_const(op, n as u32);
                } else {
                    // Count in Y, loop.
                    if self.fwd(&b) {
                        self.i("tay", Mode::Implied);
                        self.yv = None;
                        self.acc = None;
                        self.lda(&a, 0);
                    } else {
                        self.lda(&a, 0);
                        self.ldy(&b);
                    }
                    if narrow && op != BinOp::Shl {
                        self.extend8(op == BinOp::ShrS);
                    }
                    let (lp, done) = (self.fresh(), self.fresh());
                    let zero_known = matches!(self.lines.last(), Some(Line::Inst { mnem: "ldy" | "tay", .. })) && !narrow;
                    if !zero_known {
                        self.i("cpy", Mode::Imm(w(0)));
                    }
                    self.i("beq", Mode::Label(done.clone()));
                    self.label(lp.clone());
                    let steps = if self.is_even(&b) { 2 } else { 1 };
                    for _ in 0..steps {
                        match op {
                            BinOp::Shl => self.i("asl", Mode::Acc),
                            BinOp::ShrU => self.i("lsr", Mode::Acc),
                            _ => {
                                self.i("cmp", Mode::Imm(w(0x8000)));
                                self.i("ror", Mode::Acc);
                            }
                        }
                    }
                    for _ in 0..steps {
                        self.i("dey", Mode::Implied);
                    }
                    self.i("bne", Mode::Label(lp));
                    self.label(done);
                    self.yv = None;
                }
            }
            BinOp::Mul => {
                if let Some(k) = b.imm() {
                    self.mul_const(&a, k & 0xffff);
                } else if let Some(k) = a.imm() {
                    self.mul_const(&b, k & 0xffff);
                } else {
                    // The multiplier takes bytes.
                    let (x, y) = (self.is_byte(&a), self.is_byte(&b));
                    match (t == IrTy::I8 || x && y, x || y) {
                        (true, _) if self.mi.in_line && !self.in_interrupt() => {
                            let (a, b) = if self.fwd(&b) { (&b, &a) } else { (&a, &b) };
                            self.lda(a, 0);
                            let s = self.src(b, 0);
                            self.mul_bytes(&s);
                        }
                        (_, true) => {
                            let (word, byte) = if y { (&a, &b) } else { (&b, &a) };
                            self.load_a_x(word, byte);
                            self.call_helper(Helper::MulWordByte);
                        }
                        _ => {
                            self.load_a_x(&a, &b);
                            self.call_helper(Helper::Mul16);
                        }
                    }
                }
            }
            BinOp::DivU | BinOp::RemU | BinOp::DivS | BinOp::RemS => {
                let signed = matches!(op, BinOp::DivS | BinOp::RemS);
                let rem = matches!(op, BinOp::RemU | BinOp::RemS);
                if let (Some(k), false) = (b.imm().map(|v| v & 0xffff), signed) {
                    if k != 0 && k & (k - 1) == 0 {
                        self.lda(&a, 0);
                        if narrow {
                            self.extend8(false);
                        }
                        if rem {
                            self.i("and", Mode::Imm(w(k - 1)));
                        } else {
                            self.shift_const(BinOp::ShrU, k.trailing_zeros());
                        }
                        self.acc = None;
                        self.sta_reg(dst, 0);
                        return;
                    }
                }
                if let (Some(k), true, false) = (b.imm().map(|v| v & 0xffff), signed, rem) {
                    if k > 1 && k < 0x8000 && k & (k - 1) == 0 {
                        // Round toward zero: add k-1 to negatives, then shift.
                        self.lda(&a, 0);
                        if narrow {
                            self.extend8(true);
                        }
                        let skip = self.fresh();
                        self.i("cmp", Mode::Imm(w(0)));
                        self.i("bpl", Mode::Label(skip.clone()));
                        self.i("clc", Mode::Implied);
                        self.i("adc", Mode::Imm(w(k - 1)));
                        self.label(skip);
                        self.shift_const(BinOp::ShrS, k.trailing_zeros());
                        self.acc = None;
                        self.sta_reg(dst, 0);
                        return;
                    }
                }
                if narrow {
                    // Extend both operands to 16 bits in scratch.
                    self.lda(&b, 0);
                    self.extend8(signed);
                    self.i("tax", Mode::Implied);
                    self.acc = None;
                    self.lda(&a, 0);
                    self.extend8(signed);
                } else {
                    self.load_a_x(&a, &b);
                }
                self.call_helper(if signed { Helper::DivS16 } else { Helper::DivU16 });
                if let Some(other) = self.other_half(self.cur_k) {
                    let (quotient, remainder) = if rem { (other, dst) } else { (dst, other) };
                    self.acc = None;
                    if self.al.forwarded[remainder.0 as usize] {
                        // It is to be in A.
                        self.i("stx", Mode::Dp(SCRATCH_WORD));
                        self.sta_reg(quotient, 0);
                        self.i("lda", Mode::Dp(SCRATCH_WORD));
                        self.sta_reg(remainder, 0);
                        self.flags_a = true;
                        return;
                    }
                    // The remainder first: the quotient may go to X.
                    self.stx_reg(remainder, 0);
                    self.acc = None;
                    self.flags_a = false;
                    self.xv = Some(Val::Reg(remainder, 0));
                    self.sta_reg(quotient, 0);
                    return;
                }
                if rem {
                    self.i("txa", Mode::Implied);
                }
            }
        }
        self.acc = None;
        // N and Z reflect A only when the last instruction set them from A:
        // not after a helper call, and not after a variable shift's loop
        // (whose last flag-setting instruction is `dey`).
        self.flags_a = !matches!(op, BinOp::Mul | BinOp::DivU | BinOp::DivS | BinOp::RemU | BinOp::RemS) && self.last_sets_flags_from_a();
        self.sta_reg(dst, 0);
    }

    /// The last emitted line is an instruction that sets N and Z from A.
    fn last_sets_flags_from_a(&self) -> bool {
        match self.lines.last() {
            Some(Line::Inst { mnem, mode, .. }) => match *mnem {
                "lda" | "adc" | "sbc" | "and" | "ora" | "eor" | "pla" | "txa" | "tya" | "tdc" | "tsc" => true,
                "asl" | "lsr" | "rol" | "ror" | "inc" | "dec" => matches!(mode, Mode::Acc),
                _ => false,
            },
            _ => false,
        }
    }

    /// A = a, X = b (for helpers).
    /// Whether it was doubled where it was made.
    fn is_even(&self, o: &Operand) -> bool {
        let Operand::Reg(r) = o else { return false };
        let mut made = self.f.blocks.iter().flat_map(|b| &b.insts).filter(|i| i.def() == Some(*r));
        let is_param = self.f.param_regs.iter().flatten().any(|p| p == r);
        let even = matches!(
            made.next(),
            Some(Inst::Bin { op, a, b: Operand::Imm(k), .. })
                if a.reg().is_some() && match op {
                    BinOp::Shl => *k > 0,
                    BinOp::Mul | BinOp::And => k & 1 == 0,
                    _ => false,
                }
        );
        even && made.next().is_none() && !is_param
    }

    fn in_interrupt(&self) -> bool {
        self.mi.interrupt_funcs.contains(&self.f.name)
    }

    /// A 16-bit value below 256.
    fn is_byte(&self, o: &Operand) -> bool {
        self.is_clean8(o) || crate::analysis::width_of_operand(o, &self.around.width) <= 8
    }

    /// A = the low byte of A times that of `s`, in line. (The product is there
    /// eight cycles after its second factor.)
    fn mul_bytes(&mut self, s: &Src) {
        self.begin8();
        self.i("sta", Mode::Long(Expr::Num(0x4202)));
        match s {
            Src::Imm(Expr::Num(n)) => self.i("lda", Mode::Imm(Expr::Num(n & 0xff))),
            Src::X => self.i("txa", Mode::Implied),
            Src::Y => self.i("tya", Mode::Implied),
            s => self.op_src("lda", s),
        }
        self.i("sta", Mode::Long(Expr::Num(0x4203)));
        self.end8();
        self.ensure16();
        self.i("nop", Mode::Implied);
        self.i("lda", Mode::Long(Expr::Num(0x4216)));
        self.acc = None;
    }

    fn load_a_x(&mut self, a: &Operand, b: &Operand) {
        if self.fwd(b) {
            self.i("tax", Mode::Implied);
            self.xv = None;
            self.acc = None;
            self.lda(a, 0);
        } else {
            self.lda(a, 0);
            self.ldx(b);
        }
    }

    fn extend8(&mut self, signed: bool) {
        self.i("and", Mode::Imm(w(0xff)));
        if signed {
            self.i("eor", Mode::Imm(w(0x80)));
            self.i("sec", Mode::Implied);
            self.i("sbc", Mode::Imm(w(0x80)));
        }
        self.acc = None;
    }

    fn shift_const(&mut self, op: BinOp, n: u32) {
        let n = n.min(16);
        match op {
            BinOp::Shl => {
                if n >= 16 {
                    self.i("lda", Mode::Imm(w(0)));
                    return;
                }
                // The lowest bits come round through the carry.
                if n >= 12 {
                    self.i("lsr", Mode::Acc);
                    if n == 15 {
                        self.i("lda", Mode::Imm(w(0)));
                    }
                    for _ in n..16 {
                        self.i("ror", Mode::Acc);
                    }
                    if n < 15 {
                        self.i("and", Mode::Imm(w(0xffff << n & 0xffff)));
                    }
                    return;
                }
                let mut n = n;
                if n >= 8 {
                    self.i("xba", Mode::Implied);
                    self.i("and", Mode::Imm(w(0xff00)));
                    n -= 8;
                }
                for _ in 0..n {
                    self.i("asl", Mode::Acc);
                }
            }
            BinOp::ShrU => {
                if n >= 16 {
                    self.i("lda", Mode::Imm(w(0)));
                    return;
                }
                // The highest bits come round through the carry.
                if n == 15 {
                    self.i("asl", Mode::Acc);
                    self.i("lda", Mode::Imm(w(0)));
                    self.i("rol", Mode::Acc);
                    return;
                }
                if n >= 13 {
                    self.i("asl", Mode::Acc);
                    for _ in n..16 {
                        self.i("rol", Mode::Acc);
                    }
                    self.i("and", Mode::Imm(w((1 << (16 - n)) - 1)));
                    return;
                }
                let mut n = n;
                if n >= 8 {
                    self.i("xba", Mode::Implied);
                    self.i("and", Mode::Imm(w(0x00ff)));
                    n -= 8;
                }
                for _ in 0..n {
                    self.i("lsr", Mode::Acc);
                }
            }
            _ => {
                if n >= 15 {
                    // All sign bits.
                    self.i("asl", Mode::Acc);
                    self.i("lda", Mode::Imm(w(0)));
                    self.i("sbc", Mode::Imm(w(0)));
                    self.i("eor", Mode::Imm(w(0xffff)));
                    return;
                }
                let mut n = n;
                if n >= 8 {
                    // xba, sign-extend the low byte.
                    self.i("xba", Mode::Implied);
                    self.i("and", Mode::Imm(w(0x00ff)));
                    self.i("eor", Mode::Imm(w(0x0080)));
                    self.i("sec", Mode::Implied);
                    self.i("sbc", Mode::Imm(w(0x0080)));
                    n -= 8;
                }
                for _ in 0..n {
                    self.i("cmp", Mode::Imm(w(0x8000)));
                    self.i("ror", Mode::Acc);
                }
            }
        }
    }

    /// A = a * k by shifts and adds (Horner over k's bits).
    fn mul_const(&mut self, a: &Operand, k: i64) {
        let k = k & 0xffff;
        if k == 0 {
            self.i("lda", Mode::Imm(w(0)));
            return;
        }
        let neg = k > 0x8000 && (0x10000 - k).count_ones() + 1 < k.count_ones();
        let m = if neg { 0x10000 - k } else { k };
        // Bits to add and bits to subtract: 15 is 16 - 1.
        let (plus, minus) = match m {
            _ if m.count_ones() < 3 => (m, 0),
            _ => {
                let (p, n) = (((3 * m) & !m) >> 1, (m & !(3 * m)) >> 1);
                let steps = |p: i64, n: i64| 2 * (63 - (p as u64).leading_zeros()) + 6 * (p | n).count_ones();
                if steps(p, n) < steps(m, 0) {
                    (p, n)
                } else {
                    (m, 0)
                }
            }
        };
        let top = 63 - (plus as u64).leading_zeros();
        let byte = self.is_byte(a) || matches!(a, Operand::Reg(r) if self.f.ty(*r) == IrTy::I8);
        let steps = 2 * top + 6 * ((plus | minus).count_ones() - 1) + if neg { 5 } else { 0 };
        self.lda(a, 0);
        if k < 0x100 && byte && steps > 26 && self.mi.in_line && !self.in_interrupt() {
            return self.mul_bytes(&Src::Imm(w(k)));
        }
        if m.count_ones() == 1 {
            self.shift_const(BinOp::Shl, m.trailing_zeros());
        } else {
            // The multiplicand must be addressable for the adds.
            let s = match self.src(a, 0) {
                Src::InA | Src::X | Src::Y | Src::Mem(..) => {
                    self.i("sta", Mode::Dp(SCRATCH_WORD));
                    Src::Dp(SCRATCH_WORD)
                }
                s => s,
            };
            for bit in (0..top).rev() {
                self.i("asl", Mode::Acc);
                if plus >> bit & 1 != 0 {
                    self.i("clc", Mode::Implied);
                    self.op_src("adc", &s);
                } else if minus >> bit & 1 != 0 {
                    self.i("sec", Mode::Implied);
                    self.op_src("sbc", &s);
                }
            }
        }
        if neg {
            self.i("eor", Mode::Imm(w(0xffff)));
            self.i("inc", Mode::Acc);
        }
        self.acc = None;
    }

    /// Where both words of `a` are and `dst` goes, if that is one place that
    /// `inc` reaches.
    fn both_here(&mut self, dst: VReg, a: &Operand) -> Option<Spot> {
        let r = a.reg()?;
        if let (Some(to), Some(from)) = (&self.al.into[dst.0 as usize], &self.al.folded[r.0 as usize]) {
            if (&to.base, to.index, to.offset) != (&from.base, from.index, from.offset) {
                return None;
            }
            let near = matches!(&to.base, Base::Global(g) if self.global_is_near(g)) || matches!(to.base, Base::Slot(_));
            let to = to.clone();
            return near.then(|| self.place(&to, true)).filter(|p| matches!(p, Spot::Abs(_) | Spot::AbsX(_)));
        }
        match self.src(a, 0) {
            Src::Dp(d) if r == dst => Some(Spot::Dp(d)),
            Src::Abs(e) if r == dst => Some(Spot::Abs(e)),
            _ => None,
        }
    }

    /// The high word at `p` steps up or down, unless the carry is (or is not)
    /// set.
    fn carry_on(&mut self, p: &Spot, up: bool, unless: &'static str) {
        let done = self.fresh();
        self.i(unless, Mode::Label(done.clone()));
        self.mem_op(if up { "inc" } else { "dec" }, p, 1);
        self.label(done);
    }

    /// 32 bits and a constant, in place: often without a look at the high
    /// word. Is it done?
    fn step_long(&mut self, dst: VReg, a: &Operand, k: i64) -> bool {
        let k = IrTy::I32.sext(k);
        let (low, high) = (k & 0xffff, k >> 16);
        if !(low == 0 || high == 0 || high == -1) || k == 0 {
            return false;
        }
        let Some(p) = self.both_here(dst, a) else { return false };
        self.acc = None;
        match k {
            1 => {
                self.mem_op("inc", &p, 0);
                self.carry_on(&p, true, "bne");
            }
            -1 => {
                let some = self.fresh();
                self.mem_op("lda", &p, 0);
                self.i("bne", Mode::Label(some.clone()));
                self.mem_op("dec", &p, 1);
                self.label(some);
                self.mem_op("dec", &p, 0);
            }
            _ => {
                let word = (low == 0) as u32;
                self.mem_op("lda", &p, word);
                self.i("clc", Mode::Implied);
                self.i("adc", Mode::Imm(w(if low == 0 { high & 0xffff } else { low })));
                self.mem_op("sta", &p, word);
                if low != 0 {
                    self.carry_on(&p, high == 0, if high == 0 { "bcc" } else { "bcs" });
                }
            }
        }
        self.invalidate_reg(dst);
        self.acc = None;
        self.flags_a = false;
        true
    }

    /// 32 bits and a word. The high word gets the carry, and one less if the
    /// word is negative.
    fn gen_add_word(&mut self, minus: bool, signed: bool, dst: VReg, a: &Operand, b: &Operand) {
        if let Some(k) = b.imm() {
            let k = if signed { IrTy::I16.sext(k) } else { IrTy::I16.zext(k) };
            return self.gen_bin32(BinOp::Add, dst, a, &Operand::Imm(IrTy::I32.zext(if minus { -k } else { k })));
        }
        let (ready, op) = if minus { ("sec", "sbc") } else { ("clc", "adc") };
        let here = self.both_here(dst, a);
        // The word, where `sbc` can have it; an addition has it in A.
        let mut word = Src::InA;
        if minus {
            word = self.src(b, 0);
            if !matches!(word, Src::Dp(_) | Src::Abs(_)) {
                self.lda(b, 0);
                self.i("sta", Mode::Dp(SCRATCH_WORD));
                word = Src::Dp(SCRATCH_WORD);
            }
        }
        if let Some(p) = here {
            let sum = |s: &mut Self| {
                if minus {
                    s.mem_op("lda", &p, 0);
                    s.i(ready, Mode::Implied);
                    s.op_src(op, &word);
                } else {
                    s.i(ready, Mode::Implied);
                    s.mem_op(op, &p, 0);
                }
                s.mem_op("sta", &p, 0);
            };
            if signed || !minus {
                self.lda(b, 0);
            }
            if signed {
                let (negative, done) = (self.fresh(), self.fresh());
                self.i("cmp", Mode::Imm(w(0)));
                self.i("bmi", Mode::Label(negative.clone()));
                sum(self);
                self.carry_on(&p, !minus, if minus { "bcs" } else { "bcc" });
                self.i("bra", Mode::Label(done.clone()));
                self.label(negative);
                sum(self);
                self.carry_on(&p, minus, if minus { "bcc" } else { "bcs" });
                self.label(done);
            } else {
                sum(self);
                self.carry_on(&p, !minus, if minus { "bcs" } else { "bcc" });
            }
            self.invalidate_reg(dst);
            self.acc = None;
            self.flags_a = false;
            return;
        }
        // The sign in all of a word.
        const SIGN: u8 = SCRATCH_WORD + 2;
        if signed {
            self.i("stz", Mode::Dp(SIGN));
        }
        if signed || !minus {
            self.lda(b, 0);
        }
        if signed {
            let positive = self.fresh();
            self.i("cmp", Mode::Imm(w(0)));
            self.i("bpl", Mode::Label(positive.clone()));
            self.i("dec", Mode::Dp(SIGN));
            self.label(positive);
        }
        self.acc = None;
        let low = self.src(a, 0);
        if minus {
            self.op_src("lda", &low);
        }
        self.i(ready, Mode::Implied);
        self.op_src(op, if minus { &word } else { &low });
        self.acc = None;
        self.sta_reg(dst, 0);
        self.acc = None;
        let high = self.src(a, 1);
        self.op_src("lda", &high);
        self.i(op, if signed { Mode::Dp(SIGN) } else { Mode::Imm(w(0)) });
        self.acc = None;
        self.sta_reg(dst, 1);
        self.acc = None;
        self.flags_a = false;
    }

    fn gen_bin32(&mut self, op: BinOp, dst: VReg, a: &Operand, b: &Operand) {
        if let (BinOp::Add | BinOp::Sub, Some(k)) = (op, b.imm()) {
            if self.step_long(dst, a, if op == BinOp::Add { k } else { -k }) {
                return;
            }
        }
        match op {
            // Nothing is added to the low word: no carry comes from it.
            BinOp::Add | BinOp::Sub if self.known(b, 0) == Some(0) => {
                if !matches!(a, Operand::Reg(r) if *r == dst && self.home(dst) != Home::None) {
                    self.lda(a, 0);
                    self.sta_reg(dst, 0);
                }
                self.lda(a, 1);
                self.i(if op == BinOp::Add { "clc" } else { "sec" }, Mode::Implied);
                let s = self.src(b, 1);
                self.op_src(if op == BinOp::Add { "adc" } else { "sbc" }, &s);
                self.acc = None;
                self.sta_reg(dst, 1);
            }
            BinOp::Add if self.known(a, 0) == Some(0) && !self.fwd(b) => self.gen_bin32(op, dst, b, a),
            BinOp::Add | BinOp::Sub => {
                self.i(if op == BinOp::Add { "clc" } else { "sec" }, Mode::Implied);
                for k in 0..2 {
                    self.acc = None;
                    let s = self.src(a, k);
                    self.op_src("lda", &s);
                    let s = self.src(b, k);
                    self.op_src(if op == BinOp::Add { "adc" } else { "sbc" }, &s);
                    self.acc = None;
                    self.sta_reg(dst, k);
                }
            }
            BinOp::And | BinOp::Or | BinOp::Xor => {
                let m = match op {
                    BinOp::And => "and",
                    BinOp::Or => "ora",
                    _ => "eor",
                };
                for k in 0..2 {
                    // A word that the other side is a known number for.
                    let (x, y) = (self.known(a, k), self.known(b, k));
                    let one = match (op, x, y) {
                        (BinOp::And, Some(0), _) | (BinOp::And, _, Some(0)) => Some(&Operand::Imm(0)),
                        (BinOp::And, Some(0xffff), _) | (BinOp::Or | BinOp::Xor, Some(0), _) => Some(b),
                        (BinOp::And, _, Some(0xffff)) | (BinOp::Or | BinOp::Xor, _, Some(0)) => Some(a),
                        _ => None,
                    };
                    if let Some(o) = one {
                        if self.known(o, k) == Some(0) && !self.al.forwarded[dst.0 as usize] && self.al.into[dst.0 as usize].is_none() {
                            self.stz_reg(dst, k);
                        } else if !matches!(o, Operand::Reg(r) if *r == dst && self.home(dst) != Home::None) {
                            self.lda(o, k);
                            self.sta_reg(dst, k);
                        }
                        continue;
                    }
                    self.lda(a, k);
                    let s = self.src(b, k);
                    self.op_src(m, &s);
                    self.acc = None;
                    self.sta_reg(dst, k);
                }
            }
            BinOp::Shl | BinOp::ShrU | BinOp::ShrS if b.imm().is_some() => self.shift32_const(op, dst, a, b.imm().unwrap().clamp(0, 32) as u32),
            BinOp::Shl | BinOp::ShrU | BinOp::ShrS => {
                // Variable count: copy, then shift in place Y times.
                for k in 0..2 {
                    self.lda(a, k);
                    self.sta_reg(dst, k);
                }
                let (lo, hi) = match (self.src(&Operand::Reg(dst), 0), self.src(&Operand::Reg(dst), 1)) {
                    (Src::Dp(x), Src::Dp(y)) => (Mode::Dp(x), Mode::Dp(y)),
                    (Src::Abs(x), Src::Abs(y)) => (Mode::Abs(x), Mode::Abs(y)),
                    _ => {
                        self.errors.push(format!("{}: 32-bit shift destination", self.f.name));
                        return;
                    }
                };
                self.acc = None;
                let s0 = self.src(b, 0);
                self.op_src("lda", &s0);
                self.i("and", Mode::Imm(w(0x3f)));
                self.i("tay", Mode::Implied);
                let (lp, done) = (self.fresh(), self.fresh());
                self.i("beq", Mode::Label(done.clone()));
                self.label(lp.clone());
                match op {
                    BinOp::Shl => {
                        self.i("asl", lo.clone());
                        self.i("rol", hi.clone());
                    }
                    BinOp::ShrU => {
                        self.i("lsr", hi.clone());
                        self.i("ror", lo.clone());
                    }
                    _ => {
                        self.i("lda", hi.clone());
                        self.i("cmp", Mode::Imm(w(0x8000)));
                        self.i("ror", hi.clone());
                        self.i("ror", lo.clone());
                    }
                }
                self.i("dey", Mode::Implied);
                self.i("bne", Mode::Label(lp));
                self.label(done);
                self.acc = None;
                self.yv = None;
                self.invalidate_reg(dst);
            }
            BinOp::Mul | BinOp::DivU | BinOp::DivS | BinOp::RemU | BinOp::RemS => {
                for k in 0..2u32 {
                    self.acc = None;
                    let s = self.src(a, k);
                    self.op_src("lda", &s);
                    self.i("sta", Mode::Dp(0x18 + 2 * k as u8));
                }
                for k in 0..2u32 {
                    self.acc = None;
                    let s = self.src(b, k);
                    self.op_src("lda", &s);
                    self.i("sta", Mode::Dp(0x1c + 2 * k as u8));
                }
                let code = match op {
                    BinOp::Mul => 0,
                    BinOp::DivU => 1,
                    BinOp::DivS => 2,
                    BinOp::RemU => 3,
                    _ => 4,
                };
                let irq = self.mi.interrupt_funcs.contains(&self.f.name);
                if let Some(other) = self.other_half(self.cur_k) {
                    let (quotient, remainder) = if op == BinOp::RemU { (other, dst) } else { (dst, other) };
                    let divide = Helper::A32(1, irq);
                    self.helpers.insert(divide);
                    let name = self.mi.helper_name(divide);
                    self.i("jsl", Mode::Label(name));
                    self.forget();
                    self.store_a_x(quotient);
                    for k in 0..2 {
                        self.acc = None;
                        self.i("lda", Mode::Abs(Expr::Sym(self.mi.work_ram(irq), 2 * k as i64)));
                        self.sta_reg(remainder, k);
                    }
                    self.acc = None;
                    return;
                }
                self.helpers.insert(Helper::A32(code, irq));
                if code != 0 {
                    self.helpers.insert(Helper::A32(1, irq));
                } else if !irq {
                    self.helpers.insert(Helper::MulU32);
                }
                let name = self.mi.helper_name(Helper::A32(code, irq));
                self.i("jsl", Mode::Label(name));
                self.forget();
                self.store_a_x(dst);
            }
        }
    }

    fn gen_mul_wide(&mut self, signed: bool, dst: VReg, a: &Operand, b: &Operand) {
        let middle = self.f.ty(dst) == IrTy::I16;
        let byte = |s: &Self, o: &Operand| match o.imm() {
            Some(k) => IrTy::I16.zext(k) < 0x100,
            None => s.is_byte(o),
        };
        let (a, b) = if byte(self, a) && !byte(self, b) { (b, a) } else { (a, b) };
        let byte = byte(self, b);
        self.load_a_x(a, b);
        if self.mi.interrupt_funcs.contains(&self.f.name) {
            // The multiplier may be at work for what was interrupted.
            self.i("sta", Mode::Dp(0x18));
            self.i("stx", Mode::Dp(0x1c));
            for d in [0x18, 0x1c] {
                if signed {
                    self.i("lda", Mode::Dp(d));
                    self.i("asl", Mode::Acc);
                }
                self.high_from_carry(signed);
                self.i("sta", Mode::Dp(d + 2));
            }
            self.helpers.insert(Helper::A32(0, true));
            let name = self.mi.helper_name(Helper::A32(0, true));
            self.i("jsl", Mode::Label(name));
            self.forget();
            if middle {
                self.i("sta", Mode::Dp(0x18));
                self.i("stx", Mode::Dp(0x1a));
                self.i("lda", Mode::Dp(0x19));
            }
        } else {
            self.call_helper(match (middle, byte) {
                (true, _) => Helper::MulMiddle(signed, byte),
                (_, true) => Helper::MulWideByte(signed),
                _ if signed => Helper::MulS32,
                _ => Helper::MulU32,
            });
        }
        if middle {
            self.sta_reg(dst, 0);
            self.acc = Some(Val::Reg(dst, 0));
        } else {
            self.store_a_x(dst);
        }
    }

    /// A 32-bit result from A and X.
    fn store_a_x(&mut self, dst: VReg) {
        self.sta_reg(dst, 0);
        self.stx_reg(dst, 1);
        self.acc = Some(Val::Reg(dst, 0));
        self.xv = Some(Val::Reg(dst, 1));
    }

    /// The word `at` bytes into a 32-bit value in memory: 65816 words need no
    /// alignment, so shifts by 8 are free. Of the word at 3 only the lower
    /// half means anything.
    fn word_at(&self, o: &Operand, at: u8) -> Mode {
        match self.src(o, 0) {
            Src::Dp(d) => Mode::Dp(d + at),
            Src::Abs(Expr::Sym(s, n)) => Mode::Abs(Expr::Sym(s, n + at as i64)),
            s => match o.imm() {
                Some(v) => Mode::Imm(w((IrTy::I32.zext(v) >> (8 * at)) & 0xffff)),
                None => unreachable!("32-bit value in {s:?}"),
            },
        }
    }

    /// A = the high word of a result whose sign bit A held before it was
    /// shifted out: C is that bit.
    fn high_from_carry(&mut self, signed: bool) {
        self.i("lda", Mode::Imm(w(0)));
        if signed {
            self.i("sbc", Mode::Imm(w(0)));
            self.i("eor", Mode::Imm(w(0xffff)));
        }
    }

    /// A 32-bit shift by a constant. Whole bytes come from reading words at
    /// odd places, a shift by 7 or 15 from one step the other way, and what is
    /// left is done with one half in A. Every order of reads and writes here
    /// also holds for `a` in the place of `dst`.
    fn shift32_const(&mut self, op: BinOp, dst: VReg, a: &Operand, n: u32) {
        let (left, signed) = (op == BinOp::Shl, op == BinOp::ShrS);
        let at = |s: &Self, k: u8| s.word_at(a, k);
        let (m0, m1, m2, m3) = (at(self, 0), at(self, 1), at(self, 2), at(self, 3));
        self.acc = None;
        let mut rest = 0;
        match (n, left) {
            (0, _) => {
                for k in 0..2 {
                    self.lda(a, k);
                    self.sta_reg(dst, k);
                }
            }
            (7, true) => {
                self.i("lda", m3);
                self.i("lsr", Mode::Acc);
                self.i("lda", m1);
                self.i("ror", Mode::Acc);
                self.sta_reg(dst, 1);
                self.i("lda", m0);
                self.i("xba", Mode::Implied);
                self.i("and", Mode::Imm(w(0xff00)));
                self.i("ror", Mode::Acc);
                self.sta_reg(dst, 0);
            }
            (8..=14, true) => {
                self.i("lda", m1);
                self.sta_reg(dst, 1);
                self.i("lda", m0);
                self.i("xba", Mode::Implied);
                self.i("and", Mode::Imm(w(0xff00)));
                self.sta_reg(dst, 0);
                rest = n - 8;
            }
            (15, true) => {
                self.i("lda", m2);
                self.i("lsr", Mode::Acc);
                self.i("lda", m0);
                self.i("ror", Mode::Acc);
                self.sta_reg(dst, 1);
                self.i("lda", Mode::Imm(w(0)));
                self.i("ror", Mode::Acc);
                self.sta_reg(dst, 0);
            }
            (16.., true) => {
                self.i("lda", m0);
                self.shift_const(BinOp::Shl, n - 16);
                self.sta_reg(dst, 1);
                self.stz_reg(dst, 0);
            }
            (7, false) => {
                self.i("lda", m0);
                self.i("xba", Mode::Implied);
                self.i("asl", Mode::Acc);
                self.i("lda", m1);
                self.i("rol", Mode::Acc);
                self.sta_reg(dst, 0);
                self.i("lda", m2);
                self.i("xba", Mode::Implied);
                self.i("and", Mode::Imm(w(0xff)));
                self.i("rol", Mode::Acc);
                if signed {
                    self.i("eor", Mode::Imm(w(0x100)));
                    self.i("sec", Mode::Implied);
                    self.i("sbc", Mode::Imm(w(0x100)));
                }
                self.sta_reg(dst, 1);
            }
            (8..=14, false) => {
                self.i("lda", m1);
                self.sta_reg(dst, 0);
                self.i("lda", m2);
                self.i("xba", Mode::Implied);
                self.extend8(signed);
                self.sta_reg(dst, 1);
                rest = n - 8;
            }
            (15, false) => {
                self.i("lda", m0);
                self.i("asl", Mode::Acc);
                self.i("lda", m2);
                self.i("rol", Mode::Acc);
                self.sta_reg(dst, 0);
                self.high_from_carry(signed);
                if !signed {
                    self.i("rol", Mode::Acc);
                }
                self.sta_reg(dst, 1);
            }
            (16.., false) => {
                self.i("lda", m2);
                if signed && n > 16 {
                    self.shift_const(op, (n - 16).min(15));
                } else if n > 16 {
                    self.shift_const(op, n - 16);
                }
                self.sta_reg(dst, 0);
                if signed {
                    self.i("asl", Mode::Acc);
                    self.high_from_carry(true);
                    self.sta_reg(dst, 1);
                } else {
                    self.stz_reg(dst, 1);
                }
            }
            _ => rest = n,
        }
        if rest > 0 {
            // From `a`, or from what is in `dst` already.
            let from = if rest == n { a.clone() } else { Operand::Reg(dst) };
            let (lo, hi) = (self.word_at(&from, 0), self.word_at(&from, 2));
            let (to_lo, to_hi) = (self.word_at(&Operand::Reg(dst), 0), self.word_at(&Operand::Reg(dst), 2));
            self.acc = None;
            if left {
                self.i("lda", lo);
                self.i("asl", Mode::Acc);
                self.i("sta", to_lo.clone());
                self.i("lda", hi);
                self.i("rol", Mode::Acc);
                for _ in 1..rest {
                    self.i("asl", to_lo.clone());
                    self.i("rol", Mode::Acc);
                }
                self.i("sta", to_hi);
            } else {
                self.i("lda", hi);
                if signed {
                    self.i("cmp", Mode::Imm(w(0x8000)));
                    self.i("ror", Mode::Acc);
                } else {
                    self.i("lsr", Mode::Acc);
                }
                self.i("sta", to_hi.clone());
                self.i("lda", lo);
                self.i("ror", Mode::Acc);
                for _ in 1..rest {
                    self.i("lsr", to_hi.clone());
                    self.i("ror", Mode::Acc);
                }
                self.i("sta", to_lo);
                if signed && rest > 1 {
                    // The places after the first came in as zeros.
                    let s = 0x8000i64 >> (rest - 1);
                    self.i("lda", to_hi.clone());
                    self.i("eor", Mode::Imm(w(s)));
                    self.i("sec", Mode::Implied);
                    self.i("sbc", Mode::Imm(w(s)));
                    self.i("sta", to_hi);
                }
            }
        }
        self.acc = None;
        self.flags_a = false;
        self.invalidate_reg(dst);
    }

    /// A = the 16 bits of `src` from bit `n` (1 to 16) up.
    fn part32(&mut self, src: &Operand, n: u32) {
        let m = |s: &Self, k: u8| s.word_at(src, k);
        self.acc = None;
        match n {
            7 | 15 => {
                // One step left from the word a byte or two up.
                self.i("lda", m(self, 0));
                if n == 7 {
                    self.i("xba", Mode::Implied);
                }
                self.i("asl", Mode::Acc);
                self.i("lda", m(self, if n == 7 { 1 } else { 2 }));
                self.i("rol", Mode::Acc);
            }
            8 | 16 => self.i("lda", m(self, (n / 8) as u8)),
            1 | 9 => {
                self.i("lda", m(self, if n == 1 { 2 } else { 3 }));
                self.i("lsr", Mode::Acc);
                self.i("lda", m(self, if n == 1 { 0 } else { 1 }));
                self.i("ror", Mode::Acc);
            }
            5 | 6 | 13 | 14 => {
                // Left from the byte above: the bits that come in are in the
                // upper half of A, the result in scratch.
                let up = if n < 8 { 1 } else { 2 };
                self.i("lda", m(self, up));
                self.i("sta", Mode::Dp(SCRATCH_WORD));
                self.i("lda", m(self, 0));
                if up == 1 {
                    self.i("xba", Mode::Implied);
                }
                for _ in n % 8..8 {
                    self.i("asl", Mode::Acc);
                    self.i("rol", Mode::Dp(SCRATCH_WORD));
                }
                self.i("lda", Mode::Dp(SCRATCH_WORD));
            }
            _ => {
                let up = if n < 8 { 0 } else { 1 };
                self.i("lda", m(self, up + 2));
                self.i("sta", Mode::Dp(SCRATCH_WORD));
                self.i("lda", m(self, up));
                for _ in 0..n % 8 {
                    self.i("lsr", Mode::Dp(SCRATCH_WORD));
                    self.i("ror", Mode::Acc);
                }
            }
        }
        self.acc = None;
    }

    /// Does `dst` live where word `k` of `src` does?
    fn same_word(&self, dst: VReg, src: &Operand, k: u32) -> bool {
        let alone = |r: VReg| !self.al.forwarded[r.0 as usize] && self.al.folded[r.0 as usize].is_none() && self.al.into[r.0 as usize].is_none();
        let Some(s) = src.reg().filter(|s| alone(*s) && alone(dst)) else { return false };
        match (self.home(dst), self.home(s)) {
            (Home::Dp(d), Home::Dp(s)) => d == s + 2 * k as u8,
            (Home::Frame(d), Home::Frame(s)) => d == s + 2 * k,
            _ => false,
        }
    }

    /// `dst` is word `k` of `src` where that is: registers that hold the one
    /// hold the other.
    fn cut(&mut self, dst: VReg, src: &Operand, k: u32) {
        self.invalidate_reg(dst);
        let (was, is) = (src.reg().map(|s| Val::Reg(s, k)), Some(Val::Reg(dst, 0)));
        for v in [&mut self.acc, &mut self.xv, &mut self.yv] {
            if v.is_some() && *v == was {
                *v = is.clone();
            }
        }
    }

    fn gen_conv(&mut self, kind: ConvKind, dst: VReg, src: &Operand, from: IrTy) {
        if self.dead(dst) {
            return;
        }
        let to = self.f.ty(dst);
        match kind {
            ConvKind::Trunc => {
                if from == IrTy::I32 && to == IrTy::I16 && self.same_word(dst, src, 0) {
                    self.cut(dst, src, 0);
                    return;
                }
                self.lda(src, 0);
                self.sta_reg(dst, 0);
                if to == IrTy::Ptr {
                    self.lda(src, 1);
                    self.i("and", Mode::Imm(w(0xff)));
                    self.acc = None;
                    self.sta_reg(dst, 1);
                }
            }
            ConvKind::Part(16) => {
                if self.same_word(dst, src, 1) {
                    self.cut(dst, src, 1);
                    return;
                }
                self.lda(src, 1);
                self.sta_reg(dst, 0);
            }
            ConvKind::Part(n) => {
                self.part32(src, n as u32);
                self.flags_a = true;
                self.sta_reg(dst, 0);
            }
            ConvKind::Swap => {
                self.lda(src, 0);
                self.i("xba", Mode::Implied);
                self.acc = None;
                self.sta_reg(dst, 0);
            }
            ConvKind::Any => {
                let same = matches!(src, Operand::Reg(r) if !self.fwd(src) && self.home(*r) == self.home(dst) && self.home(dst) != Home::None);
                if same && !self.al.forwarded[dst.0 as usize] {
                    self.invalidate_reg(dst);
                    return;
                }
                self.lda(src, 0);
                self.sta_reg(dst, 0);
            }
            ConvKind::Zext if from == IrTy::I16 && to == IrTy::I32 && self.same_word(dst, src, 0) => {
                self.cut(dst, src, 0);
                let low = self.acc.take();
                self.stz_reg(dst, 1);
                self.acc = low;
            }
            ConvKind::Zext => {
                self.lda(src, 0);
                if from == IrTy::I8 && !self.is_clean8(src) {
                    self.i("and", Mode::Imm(w(0xff)));
                    self.acc = None;
                }
                if from == IrTy::I32 || from == IrTy::Ptr {
                    // i32 <-> ptr: copy both words.
                    self.sta_reg(dst, 0);
                    self.lda(src, 1);
                    if to == IrTy::Ptr {
                        self.i("and", Mode::Imm(w(0xff)));
                        self.acc = None;
                    }
                    self.sta_reg(dst, 1);
                    return;
                }
                self.sta_reg(dst, 0);
                if self.width(to) == 2 {
                    self.stz_reg(dst, 1);
                }
            }
            ConvKind::Sext => {
                self.lda(src, 0);
                if from == IrTy::I8 {
                    self.extend8(true);
                }
                if from == IrTy::I32 || from == IrTy::Ptr {
                    self.sta_reg(dst, 0);
                    self.lda(src, 1);
                    self.sta_reg(dst, 1);
                    return;
                }
                self.sta_reg(dst, 0);
                if self.width(to) == 2 {
                    // High word: 0, or one less.
                    let high = match self.home(dst) {
                        Home::Dp(d) => Mode::Dp(d + 2),
                        Home::Frame(off) => self.frame_mode(off + 2),
                        _ => return,
                    };
                    if !self.flags_a {
                        self.i("cmp", Mode::Imm(w(0)));
                    }
                    self.stz_reg(dst, 1);
                    let skip = self.fresh();
                    self.i("bpl", Mode::Label(skip.clone()));
                    self.i("dec", high);
                    self.label(skip);
                    self.acc = Some(Val::Reg(dst, 0));
                    self.flags_a = false;
                }
            }
        }
    }

    // ------------------------------------------------------------------ memory

    fn global_is_near(&self, g: &str) -> bool {
        self.mi.near_globals.contains(g)
    }

    /// A pointer without its bank, which is $7E, the data bank.
    fn is_near(&self, r: VReg) -> bool {
        self.f.ty(r) == IrTy::I16
    }

    /// dst = the near pointer p.
    fn assign_low(&mut self, dst: VReg, p: VReg) {
        self.lda(&Operand::Reg(p), 0);
        self.sta_reg(dst, 0);
    }

    /// `place` for a near pointer: it is an index register, and what is added
    /// to it is in the instruction.
    fn place_near(&mut self, p: VReg, addr: &Addr) -> Spot {
        let whole = Operand::Reg(p);
        let v = Self::val_of(&whole, 0);
        let Some((r, s)) = addr.index else {
            if !in_reach(addr.offset) {
                // (`abs,x` would carry into the next bank.)
                self.lda(&whole, 0);
                self.add_const(addr.offset);
                self.i("tax", Mode::Implied);
                self.acc = None;
                self.xv = None;
                return Spot::AbsX(Expr::Into(0));
            }
            let in_x = v.is_some() && self.xv == v;
            if !in_x && (self.home(p) == Home::Y || v.is_some() && self.yv == v) {
                return Spot::AbsY(Expr::Into(addr.offset));
            }
            if let (Home::Dp(d), 0, false, false) = (self.home(p), addr.offset, in_x, self.fwd(&whole)) {
                return Spot::Near(d);
            }
            self.ldx(&whole);
            return Spot::AbsX(Expr::Into(addr.offset));
        };
        let dp = match self.home(p) {
            Home::Dp(d) if in_reach(addr.offset) => d,
            _ if self.scratch_ptr == Some(p) && in_reach(addr.offset) => SCRATCH_PTR,
            _ => {
                let idx_in_a = self.al.forwarded[r.0 as usize];
                let held = self.acc.clone();
                if idx_in_a {
                    self.i("tax", Mode::Implied);
                }
                self.acc = None;
                self.lda(&whole, 0);
                if !in_reach(addr.offset) {
                    self.add_const(addr.offset);
                }
                self.i("sta", Mode::Dp(SCRATCH_PTR));
                self.acc = None;
                if idx_in_a {
                    self.i("txa", Mode::Implied);
                    self.acc = held;
                    self.xv = None;
                }
                if in_reach(addr.offset) {
                    self.scratch_ptr = Some(p);
                }
                SCRATCH_PTR
            }
        };
        if !in_reach(addr.offset) {
            self.index_scratch_ptr(r, s);
            return Spot::Near(SCRATCH_PTR);
        }
        let offset = addr.offset;
        if s == 1 && offset == 0 && !self.al.forwarded[r.0 as usize] {
            self.ldy(&Operand::Reg(r));
        } else {
            self.scaled_index_in_a(r, s, offset);
            self.i("tay", Mode::Implied);
            self.yv = None;
        }
        Spot::NearY(dp)
    }

    /// Adds an index to the pointer in the scratch direct page, in its bank.
    fn index_scratch_ptr(&mut self, r: VReg, scale: u32) {
        self.scaled_index_in_a(r, scale, 0);
        self.i("clc", Mode::Implied);
        self.i("adc", Mode::Dp(SCRATCH_PTR));
        self.i("sta", Mode::Dp(SCRATCH_PTR));
    }

    /// Emits what an access to `addr` needs (index into X or Y, pointer
    /// staging) and returns where the words are. `keep_a`: A holds a value
    /// that must survive (it is saved in scratch and reloaded).
    fn place(&mut self, addr: &Addr, keep_a: bool) -> Spot {
        // (The index of a variable goes to X.)
        let in_y = keep_a && matches!(addr.base, Base::Global(_)) && self.index_free(Home::Y);
        let saved = if keep_a && self.place_needs_a(addr) {
            if in_y {
                self.i("tay", Mode::Implied);
                self.yv = self.acc.clone();
            } else {
                self.i("sta", Mode::Dp(SAVE_A));
            }
            Some(self.acc.clone())
        } else {
            None
        };
        let p = self.place_inner(addr);
        if let Some(v) = saved {
            if in_y {
                self.i("tya", Mode::Implied);
            } else {
                self.i("lda", Mode::Dp(SAVE_A));
            }
            self.acc = v;
            self.flags_a = true;
        }
        p
    }

    fn place_needs_a(&self, addr: &Addr) -> bool {
        let base_needs = match &addr.base {
            Base::Reg(p) if self.is_near(*p) && addr.index.is_none() => !in_reach(addr.offset),
            Base::Reg(p) => !matches!(self.home(*p), Home::Dp(_)) || !in_reach(addr.offset),
            _ => false,
        };
        let idx_needs = match addr.index {
            Some((r, s)) => {
                s != 1 || matches!(addr.base, Base::Reg(_)) && addr.offset != 0 || !in_reach_of_variable(addr.offset) || self.al.forwarded[r.0 as usize]
            }
            None => false,
        };
        base_needs || idx_needs
    }

    /// A += n, whatever the carry.
    fn add_const(&mut self, n: i64) {
        match n as i16 {
            n @ -2..=2 => (0..n.abs()).for_each(|_| self.i(if n > 0 { "inc" } else { "dec" }, Mode::Acc)),
            _ => {
                self.i("clc", Mode::Implied);
                self.i("adc", Mode::Imm(w(n)));
            }
        }
    }

    /// Computes index*scale (+ add) into A.
    fn scaled_index_in_a(&mut self, r: VReg, scale: u32, add: i64) {
        self.lda(&Operand::Reg(r), 0);
        if scale.is_power_of_two() {
            self.shift_const(BinOp::Shl, scale.trailing_zeros());
        } else {
            let op = if self.al.forwarded[r.0 as usize] {
                // Value only in A: multiply from A.
                Operand::Reg(r)
            } else {
                Operand::Reg(r)
            };
            self.acc = Some(Val::Reg(r, 0));
            self.mul_const(&op, scale as i64);
        }
        if add != 0 {
            if add & 0xffff == 1 {
                self.i("inc", Mode::Acc);
            } else {
                self.i("clc", Mode::Implied);
                self.i("adc", Mode::Imm(w(add)));
            }
        }
        self.acc = None;
    }

    fn place_inner(&mut self, addr: &Addr) -> Spot {
        if let (Base::Slot(s), Some(_)) = (&addr.base, self.dynf) {
            // A slot of a frame on the hardware stack: direct page, or
            // `0,x` with X holding the offset from D when out of reach.
            let d = self.dyn_base as i64 + self.al.slot_offsets[s.0 as usize] as i64 + addr.offset;
            let near = d >= 0 && d + 4 <= 256;
            return match (addr.index, near) {
                (None, true) => Spot::Dp(d as u8),
                (None, false) => {
                    if !self.dyn_slot_x {
                        self.errors.push("internal: a frame slot out of direct-page reach".into());
                    }
                    self.i("ldx", Mode::Imm(w(d)));
                    self.xv = None;
                    Spot::DpX(0)
                }
                (Some((r, sc)), true) => {
                    if sc == 1 && !self.al.forwarded[r.0 as usize] {
                        self.ldx(&Operand::Reg(r));
                    } else {
                        self.scaled_index_in_a(r, sc, 0);
                        self.i("tax", Mode::Implied);
                        self.xv = None;
                    }
                    Spot::DpX(d as u8)
                }
                (Some((r, sc)), false) => {
                    self.scaled_index_in_a(r, sc, d);
                    self.i("tax", Mode::Implied);
                    self.xv = None;
                    Spot::DpX(0)
                }
            };
        }
        match &addr.base {
            Base::Global(_) | Base::Abs(_) | Base::Slot(_) => {
                let (expr, near) = match &addr.base {
                    Base::Global(g2) => (Expr::Sym(g2.clone(), addr.offset), self.global_is_near(g2)),
                    Base::Slot(s) => (Expr::Sym(self.frame.clone(), self.al.slot_offsets[s.0 as usize] as i64 + addr.offset), true),
                    Base::Abs(a) => {
                        let full = super::interp_add(*a, addr.offset);
                        if full >> 16 == 0x7e {
                            (Expr::Num((full & 0xffff) as i64), true)
                        } else {
                            (Expr::Num(full as i64), false)
                        }
                    }
                    _ => unreachable!(),
                };
                match addr.index {
                    None => {
                        if near {
                            Spot::Abs(expr)
                        } else {
                            Spot::Long(expr)
                        }
                    }
                    Some((r, s)) => {
                        // (Variables are from $2000 on. With more than that
                        // taken off, `abs,x` would start near the end of the
                        // bank and go on into the next one.)
                        // (An offset is a word: a big one may be less than
                        // nothing too.)
                        let under = if in_reach_of_variable(addr.offset) { 0 } else { addr.offset };
                        let expr = match &addr.base {
                            Base::Global(g) if under != 0 => Expr::Sym(g.clone(), 0),
                            Base::Slot(s) if under != 0 => Expr::Sym(self.frame.clone(), self.al.slot_offsets[s.0 as usize] as i64),
                            _ => expr,
                        };
                        if s == 1 && !self.al.forwarded[r.0 as usize] && under == 0 {
                            let v = Self::val_of(&Operand::Reg(r), 0);
                            if near && matches!(addr.base, Base::Global(_)) && self.xv != v && (self.home(r) == Home::Y || self.yv == v) {
                                return Spot::AbsY(expr);
                            }
                            self.ldx(&Operand::Reg(r));
                        } else {
                            self.scaled_index_in_a(r, s, under);
                            self.i("tax", Mode::Implied);
                            self.xv = None;
                        }
                        if near {
                            Spot::AbsX(expr)
                        } else {
                            Spot::LongX(expr)
                        }
                    }
                }
            }
            Base::Reg(p) if self.is_near(*p) => self.place_near(*p, addr),
            Base::Reg(p) if !in_reach(addr.offset) => {
                // A negative offset must wrap in the bank: add it in 16 bits
                // into a scratch pointer (Y would carry into the bank byte).
                // An index is added there too: the pointer with the offset
                // alone may be before the start of the bank, and `[d],y`
                // would come back to the start of the next one.
                let idx_in_a = addr.index.is_some_and(|(r, _)| self.al.forwarded[r.0 as usize]);
                let held = self.acc.clone();
                if idx_in_a {
                    self.i("tax", Mode::Implied);
                }
                self.acc = None;
                let s0 = self.src(&Operand::Reg(*p), 0);
                self.op_src("lda", &s0);
                self.add_const(addr.offset);
                self.i("sta", Mode::Dp(SCRATCH_PTR));
                let s1 = self.src(&Operand::Reg(*p), 1);
                self.op_src("lda", &s1);
                self.i("sta", Mode::Dp(SCRATCH_PTR + 2));
                if idx_in_a {
                    self.i("txa", Mode::Implied);
                    self.acc = held;
                    self.xv = None;
                }
                match addr.index {
                    None => Spot::Ind(SCRATCH_PTR),
                    Some((r, s)) => {
                        self.index_scratch_ptr(r, s);
                        Spot::Ind(SCRATCH_PTR)
                    }
                }
            }
            Base::Reg(p) => {
                let dp = match self.home(*p) {
                    Home::Dp(d) => d,
                    _ if self.scratch_ptr == Some(*p) && !self.fwd(&Operand::Reg(*p)) => SCRATCH_PTR,
                    _ => {
                        // Stage the pointer in scratch direct page, keeping a
                        // forwarded index (in A) in X meanwhile.
                        let idx_in_a = addr.index.is_some_and(|(r, _)| self.al.forwarded[r.0 as usize]);
                        let held = self.acc.clone();
                        if idx_in_a {
                            self.i("tax", Mode::Implied);
                        }
                        for k in 0..2 {
                            self.acc = None;
                            let s = self.src(&Operand::Reg(*p), k);
                            self.op_src("lda", &s);
                            self.i("sta", Mode::Dp(SCRATCH_PTR + 2 * k as u8));
                        }
                        self.acc = None;
                        if idx_in_a {
                            self.i("txa", Mode::Implied);
                            self.acc = held;
                            self.xv = None;
                        }
                        // (Set after the stores, which would clear it.)
                        self.scratch_ptr = Some(*p);
                        SCRATCH_PTR
                    }
                };
                match addr.index {
                    None => {
                        if addr.offset == 0 {
                            Spot::Ind(dp)
                        } else {
                            self.ldy_imm(addr.offset);
                            Spot::IndY(dp)
                        }
                    }
                    Some((r, s)) => {
                        if s == 1 && addr.offset == 0 && !self.al.forwarded[r.0 as usize] {
                            self.ldy(&Operand::Reg(r));
                        } else {
                            self.scaled_index_in_a(r, s, addr.offset);
                            self.i("tay", Mode::Implied);
                            self.yv = None;
                        }
                        Spot::IndY(dp)
                    }
                }
            }
        }
    }

    /// `mnem` on word k of a place. For IndY, word k > 0 advances Y first
    /// (callers go through words in order).
    fn mem_op(&mut self, mnem: &'static str, p: &Spot, k: u32) {
        let add = |e: &Expr, k: u32| -> Expr {
            match e {
                Expr::Sym(s, o) => Expr::Sym(s.clone(), o + 2 * k as i64),
                Expr::Num(n) => Expr::Num(n + 2 * k as i64),
                Expr::Into(n) => Expr::Into(n + 2 * k as i64),
                other => other.clone(),
            }
        };
        match p {
            Spot::Abs(e) => self.i(mnem, Mode::Abs(add(e, k))),
            Spot::Long(e) => {
                if mnem == "stz" {
                    self.i("lda", Mode::Imm(w(0)));
                    self.acc = Some(Val::Imm(0));
                    self.i("sta", Mode::Long(add(e, k)));
                } else {
                    self.i(mnem, Mode::Long(add(e, k)));
                }
            }
            Spot::AbsX(e) => self.i(mnem, Mode::AbsX(add(e, k))),
            Spot::AbsY(_) | Spot::Near(_) | Spot::NearY(_) => {
                if k > 0 {
                    match p {
                        Spot::Near(_) => self.ldy_imm(2 * k as i64),
                        Spot::NearY(_) => {
                            self.i("iny", Mode::Implied);
                            self.i("iny", Mode::Implied);
                            self.yv = None;
                        }
                        _ => {}
                    }
                }
                let mode = match p {
                    Spot::AbsY(e) => Mode::AbsY(add(e, k)),
                    Spot::Near(d) if k == 0 => Mode::DpInd(*d),
                    Spot::Near(d) | Spot::NearY(d) => Mode::DpIndY(*d),
                    _ => unreachable!(),
                };
                if mnem == "stz" {
                    self.i("lda", Mode::Imm(w(0)));
                    self.acc = Some(Val::Imm(0));
                    self.i("sta", mode);
                } else {
                    self.i(mnem, mode);
                }
            }
            Spot::LongX(e) => {
                if mnem == "stz" {
                    self.i("lda", Mode::Imm(w(0)));
                    self.acc = Some(Val::Imm(0));
                    self.i("sta", Mode::LongX(add(e, k)));
                } else {
                    self.i(mnem, Mode::LongX(add(e, k)));
                }
            }
            Spot::Dp(d) => self.i(mnem, Mode::Dp(d + 2 * k as u8)),
            Spot::DpX(d) => self.i(mnem, Mode::DpX(d + 2 * k as u8)),
            Spot::IndY(d) => {
                if k > 0 {
                    self.i("iny", Mode::Implied);
                    self.i("iny", Mode::Implied);
                    self.yv = None;
                }
                if mnem == "stz" {
                    self.i("lda", Mode::Imm(w(0)));
                    self.acc = Some(Val::Imm(0));
                    self.i("sta", Mode::DpIndLongY(*d));
                } else {
                    self.i(mnem, Mode::DpIndLongY(*d));
                }
            }
            Spot::Ind(d) => {
                if k > 0 {
                    self.ldy_imm(2 * k as i64);
                    if mnem == "stz" {
                        self.i("lda", Mode::Imm(w(0)));
                        self.acc = Some(Val::Imm(0));
                        self.i("sta", Mode::DpIndLongY(*d));
                    } else {
                        self.i(mnem, Mode::DpIndLongY(*d));
                    }
                } else if mnem == "stz" {
                    self.i("lda", Mode::Imm(w(0)));
                    self.acc = Some(Val::Imm(0));
                    self.i("sta", Mode::DpIndLong(*d));
                } else {
                    self.i(mnem, Mode::DpIndLong(*d));
                }
            }
        }
    }

    fn gen_store(&mut self, addr: &Addr, src: &Operand, ty: IrTy, volatile: bool) {
        if matches!(src, Operand::Reg(r) if self.al.into[r.0 as usize].is_some()) {
            return;
        }
        let src_in_a = self.fwd(src);
        let place = self.place(addr, src_in_a);
        let n = self.width(ty);
        if ty == IrTy::I8 {
            if src.imm() == Some(0) && matches!(place, Spot::Abs(_) | Spot::AbsX(_) | Spot::Dp(_) | Spot::DpX(_)) {
                self.begin8();
                self.mem_op("stz", &place, 0);
                self.end8();
                return;
            }
            if src_in_a || self.acc == Self::val_of(src, 0) && self.acc.is_some() {
                self.begin8();
            } else {
                // Load the byte in 8-bit mode too, so consecutive byte
                // stores share one `sep`.
                self.begin8();
                let s = self.src(src, 0);
                match s {
                    Src::Imm(Expr::Num(n)) => self.i("lda", Mode::Imm(Expr::Num(n & 0xff))),
                    Src::X => self.i("txa", Mode::Implied),
                    Src::Y => self.i("tya", Mode::Implied),
                    other => self.op_src("lda", &other),
                }
                self.acc = None;
            }
            self.mem_op("sta", &place, 0);
            self.end8();
            let _ = volatile;
            return;
        }
        for k in 0..n {
            if self.src(src, k) == Src::Imm(Expr::Num(0)) && !src_in_a {
                self.mem_op("stz", &place, k);
                continue;
            }
            self.lda(src, k);
            self.mem_op("sta", &place, k);
        }
    }

    /// dst (ptr) = address.
    fn gen_lea_into(&mut self, addr: &Addr, dst: VReg) {
        // The low word, which is all of a near pointer.
        let low_only = self.is_near(dst);
        match &addr.base {
            Base::Reg(p) => {
                match addr.index {
                    Some((r, s)) => {
                        self.scaled_index_in_a(r, s, addr.offset);
                        self.i("clc", Mode::Implied);
                        let sp = self.src(&Operand::Reg(*p), 0);
                        self.op_src("adc", &sp);
                    }
                    None if addr.offset == 0 && low_only => return self.assign_low(dst, *p),
                    None if low_only && self.is_near(*p) => return self.gen_bin(BinOp::Add, dst, &Operand::Reg(*p), &Operand::Imm(addr.offset)),
                    None => {
                        self.lda(&Operand::Reg(*p), 0);
                        if addr.offset != 0 {
                            self.add_const(addr.offset);
                        }
                    }
                }
                self.acc = None;
                self.sta_reg(dst, 0);
                if low_only {
                } else if self.is_near(*p) {
                    self.i("lda", Mode::Imm(Expr::Num(0x7e)));
                    self.acc = None;
                    self.sta_reg(dst, 1);
                } else if self.home(*p) != self.home(dst) || self.home(dst) == Home::None {
                    self.lda(&Operand::Reg(*p), 1);
                    self.sta_reg(dst, 1);
                }
            }
            Base::Slot(s) => {
                let off = self.al.slot_offsets[s.0 as usize] as i64 + addr.offset;
                match addr.index {
                    Some((r, sc)) => {
                        self.scaled_index_in_a(r, sc, 0);
                        self.frame_addr_in_a(off, true);
                    }
                    None => self.frame_addr_in_a(off, false),
                }
                self.acc = None;
                self.sta_reg(dst, 0);
                if low_only {
                    return;
                }
                self.i("lda", Mode::Imm(Expr::Num(0x7e)));
                self.acc = None;
                self.sta_reg(dst, 1);
            }
            other => {
                let (lo, bank) = match other {
                    Base::Global(g) => (Expr::Sym(g.clone(), addr.offset), Expr::Bank(g.clone())),
                    Base::Abs(a) => {
                        let full = super::interp_add(*a, addr.offset);
                        (Expr::Num((full & 0xffff) as i64), Expr::Num((full >> 16) as i64))
                    }
                    Base::Reg(_) | Base::Slot(_) => unreachable!(),
                };
                match addr.index {
                    Some((r, s)) => {
                        self.scaled_index_in_a(r, s, 0);
                        self.i("clc", Mode::Implied);
                        self.i("adc", Mode::Imm(lo));
                    }
                    None => self.i("lda", Mode::Imm(lo)),
                }
                self.acc = None;
                self.sta_reg(dst, 0);
                if low_only {
                    return;
                }
                self.i("lda", Mode::Imm(bank));
                self.acc = None;
                self.sta_reg(dst, 1);
            }
        }
    }

    /// Materialises an address into a direct-page pointer (4 bytes at `dp`).
    fn addr_to_dp(&mut self, addr: &Addr, dp: u8) {
        match &addr.base {
            Base::Reg(p) => {
                match addr.index {
                    Some((r, s)) => {
                        self.scaled_index_in_a(r, s, addr.offset);
                        self.i("clc", Mode::Implied);
                        let sp = self.src(&Operand::Reg(*p), 0);
                        self.op_src("adc", &sp);
                    }
                    None => {
                        self.acc = None;
                        let sp = self.src(&Operand::Reg(*p), 0);
                        self.op_src("lda", &sp);
                        if addr.offset != 0 {
                            self.add_const(addr.offset);
                        }
                    }
                }
                self.i("sta", Mode::Dp(dp));
                if self.is_near(*p) {
                    self.i("lda", Mode::Imm(Expr::Num(0x7e)));
                } else {
                    let sp = self.src(&Operand::Reg(*p), 1);
                    self.op_src("lda", &sp);
                }
                self.i("sta", Mode::Dp(dp + 2));
            }
            Base::Slot(s) => {
                let off = self.al.slot_offsets[s.0 as usize] as i64 + addr.offset;
                match addr.index {
                    Some((r, sc)) => {
                        self.scaled_index_in_a(r, sc, 0);
                        self.frame_addr_in_a(off, true);
                    }
                    None => self.frame_addr_in_a(off, false),
                }
                self.i("sta", Mode::Dp(dp));
                self.i("lda", Mode::Imm(Expr::Num(0x7e)));
                self.i("sta", Mode::Dp(dp + 2));
            }
            other => {
                let (lo, bank) = match other {
                    Base::Global(g) => (Expr::Sym(g.clone(), addr.offset), Expr::Bank(g.clone())),
                    Base::Abs(a) => {
                        let full = super::interp_add(*a, addr.offset);
                        (Expr::Num((full & 0xffff) as i64), Expr::Num((full >> 16) as i64))
                    }
                    Base::Reg(_) | Base::Slot(_) => unreachable!(),
                };
                match addr.index {
                    Some((r, s)) => {
                        self.scaled_index_in_a(r, s, 0);
                        self.i("clc", Mode::Implied);
                        self.i("adc", Mode::Imm(lo));
                    }
                    None => self.i("lda", Mode::Imm(lo)),
                }
                self.i("sta", Mode::Dp(dp));
                self.i("lda", Mode::Imm(bank));
                self.i("sta", Mode::Dp(dp + 2));
            }
        }
        self.acc = None;
        self.flags_a = false;
    }

    /// Where a block is, if its words can be reached without a new pointer:
    /// at a fixed address, or through a pointer in direct page (which one, and
    /// the offset from it).
    fn block_at(&self, a: &Addr) -> Option<Block> {
        if a.index.is_some() {
            return None;
        }
        match &a.base {
            Base::Slot(s) if self.dynf.is_none() => Some(Block::Near(Expr::Sym(self.frame.clone(), self.al.slot_offsets[s.0 as usize] as i64 + a.offset))),
            Base::Global(g) if self.global_is_near(g) => Some(Block::Near(Expr::Sym(g.clone(), a.offset))),
            Base::Global(g) => Some(Block::Far(Expr::Sym(g.clone(), a.offset))),
            Base::Reg(p) if self.is_near(*p) => (0..0x4000).contains(&a.offset).then_some(Block::By(*p, a.offset)),
            Base::Reg(p) if (0..0x4000).contains(&a.offset) => match self.home(*p) {
                Home::Dp(d) => Some(Block::Through(d, a.offset)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The word at `at` of a block.
    fn block_op(&mut self, mnem: &'static str, b: &Block, at: i64) {
        let plus = |e: &Expr| match e {
            Expr::Sym(s, o) => Expr::Sym(s.clone(), o + at),
            e => e.clone(),
        };
        match b {
            Block::Near(e) => self.i(mnem, Mode::Abs(plus(e))),
            Block::Far(e) => self.i(mnem, Mode::Long(plus(e))),
            Block::By(p, o) => {
                let addr = Addr { base: Base::Reg(*p), offset: o + at, index: None, place: Place::default() };
                let spot = self.place_near(*p, &addr);
                self.mem_op(mnem, &spot, 0);
            }
            Block::Through(d, o) if o + at == 0 => self.i(mnem, Mode::DpIndLong(*d)),
            Block::Through(d, o) => {
                self.ldy_imm(o + at);
                self.i(mnem, Mode::DpIndLongY(*d));
            }
        }
    }

    /// Offsets of the words that cover a block; the last overlaps the one
    /// before it when the size is odd.
    fn block_words(size: u32) -> Vec<i64> {
        (0..size / 2).map(|k| 2 * k as i64).chain((size % 2 == 1).then_some(size as i64 - 2)).collect()
    }

    fn gen_memcpy(&mut self, dst: &Addr, src: &Addr, size: u32) {
        if let (Some(d), Some(s), 2..=16) = (self.block_at(dst), self.block_at(src), size) {
            if let (Block::By(p, _), Block::By(q, _)) = (&d, &s) {
                // One in each index register.
                self.ldy(&Operand::Reg(*p));
                self.ldx(&Operand::Reg(*q));
            }
            for at in Self::block_words(size) {
                self.block_op("lda", &s, at);
                self.block_op("sta", &d, at);
            }
            self.acc = None;
            self.flags_a = false;
            return;
        }
        // To work RAM bank $7E, the data bank, from a bank known when linking.
        if let (Some(d @ (Block::Near(_) | Block::By(..))), Some(s @ (Block::Near(_) | Block::By(..) | Block::Far(_))), 17..) =
            (self.block_at(dst), self.block_at(src), size)
        {
            let bank = match &s {
                Block::Far(Expr::Sym(g, _)) => Expr::Bank(g.clone()),
                _ => Expr::Num(0x7e),
            };
            for (b, load, move_a) in [(&s, "ldx", "tax"), (&d, "ldy", "tay")] {
                match b {
                    Block::Near(e) | Block::Far(e) => self.i(load, Mode::Imm(e.clone())),
                    Block::By(p, 0) if load == "ldx" => self.ldx(&Operand::Reg(*p)),
                    Block::By(p, 0) => self.ldy(&Operand::Reg(*p)),
                    Block::By(p, o) => {
                        self.lda(&Operand::Reg(*p), 0);
                        self.i("clc", Mode::Implied);
                        self.i("adc", Mode::Imm(w(*o)));
                        self.i(move_a, Mode::Implied);
                        self.acc = None;
                    }
                    Block::Through(..) => unreachable!(),
                }
            }
            self.i("lda", Mode::Imm(w(size as i64 - 1)));
            self.i("mvn", Mode::Move(bank, Expr::Num(0x7e)));
            self.forget();
            return;
        }
        self.addr_to_dp(src, SCRATCH_PTR2);
        self.addr_to_dp(dst, SCRATCH_PTR);
        self.copy_loop(size, true);
    }

    fn gen_memset(&mut self, dst: &Addr, val: u8, size: u32) {
        let v = (val as i64) | ((val as i64) << 8);
        match self.block_at(dst) {
            Some(d) if (2..=16).contains(&size) => {
                let zero = v == 0 && matches!(d, Block::Near(_) | Block::By(..));
                if !zero {
                    self.i("lda", Mode::Imm(w(v)));
                }
                for at in Self::block_words(size) {
                    self.block_op(if zero { "stz" } else { "sta" }, &d, at);
                }
                self.acc = None;
                self.flags_a = false;
                return;
            }
            Some(Block::Near(Expr::Sym(s, o))) if (17..0x8000).contains(&size) => {
                let lp = self.fresh();
                if v != 0 {
                    self.i("lda", Mode::Imm(w(v)));
                }
                let store = if v == 0 { "stz" } else { "sta" };
                if size % 2 == 1 {
                    self.i(store, Mode::Abs(Expr::Sym(s.clone(), o + size as i64 - 2)));
                }
                self.i("ldx", Mode::Imm(w((size / 2 * 2) as i64 - 2)));
                self.label(lp.clone());
                self.i(store, Mode::AbsX(Expr::Sym(s, o)));
                self.i("dex", Mode::Implied);
                self.i("dex", Mode::Implied);
                self.i("bpl", Mode::Label(lp));
                self.forget();
                return;
            }
            _ => {}
        }
        self.addr_to_dp(dst, SCRATCH_PTR);
        self.i("lda", Mode::Imm(w(v)));
        self.copy_loop(size, false);
    }

    /// Copies (or fills with A) `size` bytes to [$1c] from [$18].
    fn copy_loop(&mut self, size: u32, copy: bool) {
        let words = size / 2;
        if words > 0 {
            if words <= 4 {
                for k in 0..words {
                    self.i("ldy", Mode::Imm(w((2 * k) as i64)));
                    if copy {
                        self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
                    }
                    self.i("sta", Mode::DpIndLongY(SCRATCH_PTR));
                }
            } else {
                let lp = self.fresh();
                self.i("ldy", Mode::Imm(w((2 * (words - 1)) as i64)));
                self.label(lp.clone());
                if copy {
                    self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
                }
                self.i("sta", Mode::DpIndLongY(SCRATCH_PTR));
                self.i("dey", Mode::Implied);
                self.i("dey", Mode::Implied);
                self.i("bpl", Mode::Label(lp));
            }
        }
        if size % 2 == 1 {
            self.i("ldy", Mode::Imm(w((size - 1) as i64)));
            self.begin8();
            if copy {
                self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
            }
            self.i("sta", Mode::DpIndLongY(SCRATCH_PTR));
            self.end8();
        }
        self.forget();
    }

    // ------------------------------------------------------------------ calls

    fn call_helper(&mut self, h: Helper) {
        let h = if self.mi.interrupt_funcs.contains(&self.f.name) {
            match h {
                Helper::Mul16 | Helper::MulWordByte => Helper::Mul16Soft,
                Helper::DivU16 => Helper::DivU16Soft,
                Helper::DivS16 => Helper::DivS16Soft,
                o => o,
            }
        } else {
            h
        };
        self.helpers.insert(h);
        if h == Helper::DivS16 {
            self.helpers.insert(Helper::DivU16);
        }
        if h == Helper::DivS16Soft {
            self.helpers.insert(Helper::DivU16Soft);
        }
        let name = self.mi.helper_name(h);
        self.i("jsl", Mode::Label(name));
        self.xv = None;
        self.yv = None;
        self.acc = None;
    }

    /// Writes a call's arguments into the callee's parameter homes: frame
    /// words first, then direct-page words in an order that never overwrites
    /// a word another argument still has to be read from, index registers
    /// last.
    fn pass_internal_args(&mut self, info: &crate::FuncInfo, args: &[Operand], sret: Option<&Addr>) {
        let callee_frame = |o: u32| Expr::Sym(info.frame_sym.clone(), o as i64);
        // (target home, source operand, words)
        let mut dp_moves: Vec<(u8, Operand, u32)> = Vec::new();
        let mut xy_moves: Vec<(Home, Operand)> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let Some(p) = info.params.get(i) else { break };
            match p {
                ParamKind::Scalar(t) => {
                    let words = self.width(*t);
                    match info.param_homes[i] {
                        Some(Home::Frame(o)) => {
                            for k in 0..words {
                                if self.src(a, k) == Src::Imm(Expr::Num(0)) {
                                    self.i("stz", Mode::Abs(callee_frame(o + 2 * k)));
                                } else {
                                    self.lda(a, k);
                                    self.i("sta", Mode::Abs(callee_frame(o + 2 * k)));
                                }
                            }
                        }
                        Some(Home::Dp(d)) => dp_moves.push((d, a.clone(), words)),
                        Some(h @ (Home::X | Home::Y)) => xy_moves.push((h, a.clone())),
                        _ => {}
                    }
                }
                ParamKind::Aggregate(n) => {
                    let po = info.param_offsets[i];
                    let addr = match a {
                        Operand::Reg(r) => Addr { base: Base::Reg(*r), offset: 0, index: None, place: Place::default() },
                        Operand::Global(g, o) => Addr { base: Base::Global(g.clone()), offset: *o, index: None, place: Place::default() },
                        Operand::Slot(s, o) => Addr { base: Base::Slot(*s), offset: *o, index: None, place: Place::default() },
                        Operand::Imm(v) => Addr { base: Base::Abs(*v as u32), offset: 0, index: None, place: Place::default() },
                    };
                    self.addr_to_dp(&addr, SCRATCH_PTR2);
                    let mut k = 0;
                    while k < *n {
                        self.i("ldy", Mode::Imm(w(k as i64)));
                        self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
                        self.i("sta", Mode::Abs(callee_frame(po + k)));
                        k += 2;
                    }
                    self.forget();
                }
            }
        }
        // The hidden result pointer is formed in scratch now (its address
        // may read argument sources) but written to a direct-page home only
        // after the parallel move below: written first, it would overwrite
        // sources still to be read (F34).
        let mut sret_dp: Option<u8> = None;
        if let Some(sa) = sret {
            self.addr_to_dp(sa, SCRATCH_PTR);
            match info.sret_home {
                Some(Home::Dp(d)) => sret_dp = Some(d),
                Some(Home::Frame(o)) => {
                    for k in 0..2u32 {
                        self.i("lda", Mode::Dp(SCRATCH_PTR + 2 * k as u8));
                        self.i("sta", Mode::Abs(callee_frame(o + 2 * k)));
                    }
                }
                _ => {}
            }
        }
        // Every direct-page word this call's staging writes.
        let mut dp_targets: Vec<u8> = Vec::new();
        for (d, _, words) in &dp_moves {
            for k in 0..*words {
                dp_targets.push(d + 2 * k as u8);
            }
        }
        if let Some(d) = sret_dp {
            dp_targets.extend([d, d + 2]);
        }
        // Index-register arguments are loaded last; one whose source is a
        // direct-page word about to be overwritten is parked on the stack
        // first and pulled into its register at the end.
        let mut xy_parked: Vec<Home> = Vec::new();
        for (h, src) in &xy_moves {
            let rd: Vec<u8> = (0..1)
                .filter_map(|k| match self.src(src, k) {
                    Src::Dp(d) => Some(d),
                    _ => None,
                })
                .collect();
            if rd.iter().any(|d| dp_targets.contains(d)) {
                self.lda(src, 0);
                self.i("pha", Mode::Implied);
                xy_parked.push(*h);
            }
        }
        xy_moves.retain(|(h, _)| !xy_parked.contains(h));
        // Direct-page targets: parallel move.
        let reads = |o: &Operand, g: &Self| -> Vec<u8> {
            match o {
                Operand::Reg(r) => match g.home(*r) {
                    Home::Dp(d) => {
                        if g.width(g.f.ty(*r)) == 2 {
                            vec![d, d + 2]
                        } else {
                            vec![d]
                        }
                    }
                    _ => vec![],
                },
                _ => vec![],
            }
        };
        let mut pending = dp_moves;
        let mut stash: Vec<(u8, u32)> = Vec::new(); // pushed on the stack: (target, words)
        while !pending.is_empty() {
            let pos = pending.iter().position(|(d, _, words)| {
                let targets: Vec<u8> = (0..*words).map(|k| d + 2 * k as u8).collect();
                pending.iter().all(|(d2, src, _)| {
                    let _ = d2;
                    reads(src, self).iter().all(|r| !targets.contains(r)) || reads(src, self) == targets && *d2 == *d
                })
            });
            match pos {
                Some(p) => {
                    let (d, src, words) = pending.remove(p);
                    for k in 0..words {
                        if self.src(&src, k) == Src::Dp(d + 2 * k as u8) {
                            continue;
                        }
                        if self.src(&src, k) == Src::Imm(Expr::Num(0)) {
                            self.i("stz", Mode::Dp(d + 2 * k as u8));
                            continue;
                        }
                        self.lda(&src, k);
                        self.i("sta", Mode::Dp(d + 2 * k as u8));
                        self.acc = None;
                    }
                }
                None => {
                    // A cycle: park one source on the stack.
                    let (d, src, words) = pending.remove(0);
                    for k in (0..words).rev() {
                        self.lda(&src, k);
                        self.i("pha", Mode::Implied);
                    }
                    stash.push((d, words));
                }
            }
        }
        for (d, words) in stash.into_iter().rev() {
            for k in 0..words {
                self.i("pla", Mode::Implied);
                self.i("sta", Mode::Dp(d + 2 * k as u8));
            }
            self.acc = None;
        }
        if let Some(d) = sret_dp {
            for k in 0..2u8 {
                self.i("lda", Mode::Dp(SCRATCH_PTR + 2 * k));
                self.i("sta", Mode::Dp(d + 2 * k));
            }
            self.acc = None;
        }
        for h in xy_parked.into_iter().rev() {
            self.i(if h == Home::X { "plx" } else { "ply" }, Mode::Implied);
        }
        // Index registers last (X and Y may swap).
        let xs = xy_moves.iter().find(|m| m.0 == Home::X).map(|m| m.1.clone());
        let ys = xy_moves.iter().find(|m| m.0 == Home::Y).map(|m| m.1.clone());
        let src_is = |o: &Option<Operand>, g: &Self, want: Src| o.as_ref().is_some_and(|o| g.src(o, 0) == want);
        if src_is(&xs, self, Src::Y) && src_is(&ys, self, Src::X) {
            self.i("txa", Mode::Implied);
            self.i("tyx", Mode::Implied);
            self.i("tay", Mode::Implied);
            self.acc = None;
        } else if src_is(&ys, self, Src::X) {
            // Y first reads X before X is overwritten.
            if let Some(y) = &ys {
                self.ldy(y);
            }
            if let Some(x) = &xs {
                self.ldx(x);
            }
        } else {
            if let Some(x) = &xs {
                self.ldx(x);
            }
            if let Some(y) = &ys {
                self.ldy(y);
            }
        }
        self.xv = None;
        self.yv = None;
    }

    /// pass_internal_args from a function whose D points at its own frame:
    /// the callee's direct-page homes are absolute ($7E:00xx is bank 0's
    /// direct page), so no source (in this frame) can be overwritten.
    fn pass_internal_args_abs(&mut self, info: &crate::FuncInfo, args: &[Operand], sret: Option<&Addr>) {
        let callee_frame = |o: u32| Expr::Sym(info.frame_sym.clone(), o as i64);
        let abs = |d: u8| Mode::Abs(Expr::Num(d as i64));
        let mut xy_moves: Vec<(Home, Operand)> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let Some(p) = info.params.get(i) else { break };
            match p {
                ParamKind::Scalar(t) => {
                    let words = self.width(*t);
                    let target = match info.param_homes[i] {
                        Some(Home::Frame(o)) => (0..words).map(|k| Mode::Abs(callee_frame(o + 2 * k))).collect(),
                        Some(Home::Dp(d)) => (0..words).map(|k| abs(d + 2 * k as u8)).collect(),
                        Some(h @ (Home::X | Home::Y)) => {
                            xy_moves.push((h, a.clone()));
                            Vec::new()
                        }
                        _ => Vec::new(),
                    };
                    for (k, m) in target.into_iter().enumerate() {
                        if self.src(a, k as u32) == Src::Imm(Expr::Num(0)) {
                            self.i("stz", m);
                        } else {
                            self.lda(a, k as u32);
                            self.i("sta", m);
                        }
                    }
                }
                ParamKind::Aggregate(n) => {
                    let po = info.param_offsets[i];
                    let addr = match a {
                        Operand::Reg(r) => Addr { base: Base::Reg(*r), offset: 0, index: None, place: Place::default() },
                        Operand::Global(g, o) => Addr { base: Base::Global(g.clone()), offset: *o, index: None, place: Place::default() },
                        Operand::Slot(s, o) => Addr { base: Base::Slot(*s), offset: *o, index: None, place: Place::default() },
                        Operand::Imm(v) => Addr { base: Base::Abs(*v as u32), offset: 0, index: None, place: Place::default() },
                    };
                    self.addr_to_dp(&addr, SCRATCH_PTR2);
                    let mut k = 0;
                    while k < *n {
                        self.i("ldy", Mode::Imm(w(k as i64)));
                        self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
                        self.i("sta", Mode::Abs(callee_frame(po + k)));
                        k += 2;
                    }
                    self.forget();
                }
            }
        }
        if let Some(sa) = sret {
            self.addr_to_dp(sa, SCRATCH_PTR);
            let targets: Vec<Mode> = match info.sret_home {
                Some(Home::Dp(d)) => vec![abs(d), abs(d + 2)],
                Some(Home::Frame(o)) => vec![Mode::Abs(callee_frame(o)), Mode::Abs(callee_frame(o + 2))],
                _ => vec![],
            };
            for (k, m) in targets.into_iter().enumerate() {
                self.i("lda", Mode::Dp(SCRATCH_PTR + 2 * k as u8));
                self.i("sta", m);
            }
            self.acc = None;
        }
        for (h, src) in &xy_moves {
            if *h == Home::X {
                self.ldx(src);
            } else {
                self.ldy(src);
            }
        }
        self.xv = None;
        self.yv = None;
    }

    fn gen_call(&mut self, dst: Option<VReg>, callee: &Callee, args: &[Operand], arg_tys: &[IrTy], sret: Option<&Addr>) {
        let internal = match callee {
            // A variadic function finds its arguments on the stack.
            Callee::Direct(n) => self.mi.funcs.get(n).filter(|i| !i.variadic).cloned(),
            Callee::Indirect(_) => None,
        };
        if let Some(info) = internal {
            // A call inside a recursive component: the callee may reuse any
            // member's static frame, this function's included, so every
            // member's frame is saved on the hardware stack around it.
            let callee_name = match callee {
                Callee::Direct(n) => n.clone(),
                _ => String::new(),
            };
            let scc = match (self.mi.scc_of.get(&self.f.name), self.mi.scc_of.get(&callee_name)) {
                (Some(a), Some(b)) if a == b => Some(*a),
                _ => None,
            };
            // (A frame on the hardware stack needs no saving.)
            let saved = if self.dynf.is_some() { None } else { scc.and_then(|_| self.save_range(dst)) };
            if let Some(r) = saved {
                self.emit_save(r);
            }
            self.acc = None;
            if info.dyn_frame.is_some() {
                // The callee makes its own frame: arguments on the stack.
                let pushed = self.push_call_args(args, arg_tys, &info.params, sret);
                self.i("jsl", Mode::Label(info.body_label.clone()));
                self.pop_args(pushed, dst.is_some());
            } else if self.dynf.is_some() {
                // A static-frame callee runs with D = 0.
                self.pass_internal_args_abs(&info, args, sret);
                self.i("phd", Mode::Implied);
                self.i("pea", Mode::Abs(Expr::Num(0)));
                self.i("pld", Mode::Implied);
                self.i("jsl", Mode::Label(info.body_label.clone()));
                self.i("pld", Mode::Implied);
            } else {
                self.pass_internal_args(&info, args, sret);
                self.i("jsl", Mode::Label(info.body_label.clone()));
            }
            if let Some(r) = saved {
                self.i("sta", Mode::Dp(0x18));
                self.i("stx", Mode::Dp(0x1a));
                self.emit_restore(r);
                self.i("lda", Mode::Dp(0x18));
                self.i("ldx", Mode::Dp(0x1a));
            }
            self.forget();
            if let Some(d) = dst {
                let t = self.f.ty(d);
                self.acc = None;
                self.sta_reg_after_call(d, 0);
                if self.width(t) == 2 {
                    self.stx_reg(d, 1);
                }
                self.acc = Some(Val::Reg(d, 0));
                self.flags_a = false;
            }
            return;
        }
        // Code outside the module (or behind a pointer) may call back into
        // this function's recursive component: save its frames around the
        // call, as for direct recursion.
        let saved = match (self.mi.scc_of.get(&self.f.name), callee) {
            _ if self.dynf.is_some() => None,
            (Some(_), Callee::Direct(n)) if !crate::may_call_back(n) => None,
            (Some(_), _) => self.save_range(dst),
            (None, _) => None,
        };
        if let Some(r) = saved {
            self.emit_save(r);
        }
        self.acc = None;
        self.gen_abi_call(dst, callee, args, arg_tys, sret);
        if let Some(r) = saved {
            self.emit_restore(r);
            // The result was already stored by gen_abi_call; a result homed
            // in the frame was just overwritten by the restore, so store it
            // again from where the callee left it.
            self.forget();
            // A result homed in the direct page is untouched by the restore
            // (and may itself sit on $02/$04, so those no longer hold the
            // result's high word): only frame and register homes are stored
            // again.
            if let Some(d) = dst.filter(|d| !matches!(self.home(*d), Home::Dp(_))) {
                let t = self.f.ty(d);
                self.i("lda", Mode::Dp(0));
                self.acc = None;
                self.sta_reg(d, 0);
                if self.width(t) == 2 {
                    self.i("lda", Mode::Dp(if t == IrTy::I32 { 4 } else { 2 }));
                    self.acc = None;
                    self.sta_reg(d, 1);
                    self.acc = None;
                    self.lda(&Operand::Reg(d), 0);
                }
            }
        }
    }

    /// The part of this function's static frame to save around a call that
    /// may re-enter its recursive component: the frame words of values live
    /// across the call. Every active member of a component saves its own
    /// frame at its own re-entering call sites, so the caller's frame is all
    /// that needs saving here. Address-taken slots are left out: the callee
    /// may write them through a pointer (out-parameters, struct results) and
    /// restoring would undo that (the one case static frames cannot cover:
    /// see PLAN.md). Returns (offset, bytes).
    fn save_range(&mut self, dst: Option<VReg>) -> Option<(u32, u32)> {
        if self.live_after.as_ref().is_none_or(|(bi, _)| *bi != self.cur_bi) {
            let around = self.around.clone();
            let lv = &around.live;
            self.live_after = Some((self.cur_bi, crate::analysis::live_after(self.f, lv, self.cur_bi)));
        }
        let live = &self.live_after.as_ref().unwrap().1[self.cur_k];
        let (mut lo, mut hi) = (u32::MAX, 0u32);
        for v in live.iter() {
            if Some(VReg(v)) == dst {
                continue;
            }
            if let Home::Frame(o) = self.al.homes[v as usize] {
                lo = lo.min(o);
                hi = hi.max(o + 2 * self.width(self.f.ty(VReg(v))));
            }
        }
        if hi == 0 {
            return None;
        }
        let n = hi - lo;
        if n > SAVE_CAP {
            self.errors.push(format!(
                "{} bytes of frame are live across a call that may re-enter this function; the save on the hardware stack is limited to {} bytes",
                n, SAVE_CAP
            ));
            return None;
        }
        Some((lo, n))
    }

    /// Saves frame bytes [lo, lo+n) on the hardware stack: pushes for a few
    /// words, a block move for more.
    fn emit_save(&mut self, (lo, n): (u32, u32)) {
        if n <= 16 {
            for k in (0..n / 2).rev() {
                self.i("lda", Mode::Abs(self.frame_expr(lo + 2 * k)));
                self.i("pha", Mode::Implied);
            }
        } else {
            self.i("tsc", Mode::Implied);
            self.i("sec", Mode::Implied);
            self.i("sbc", Mode::Imm(w(n as i64)));
            self.i("tcs", Mode::Implied);
            self.i("inc", Mode::Acc);
            self.i("tay", Mode::Implied);
            self.i("ldx", Mode::Imm(self.frame_expr(lo)));
            self.i("lda", Mode::Imm(w(n as i64 - 1)));
            self.i("phb", Mode::Implied);
            self.i("mvn", Mode::Move(Expr::Num(0x7e), Expr::Num(0x00)));
            self.i("plb", Mode::Implied);
        }
        self.forget();
    }

    fn emit_restore(&mut self, (lo, n): (u32, u32)) {
        if n <= 16 {
            for k in 0..n / 2 {
                self.i("pla", Mode::Implied);
                self.i("sta", Mode::Abs(self.frame_expr(lo + 2 * k)));
            }
        } else {
            self.i("tsc", Mode::Implied);
            self.i("inc", Mode::Acc);
            self.i("tax", Mode::Implied);
            self.i("ldy", Mode::Imm(self.frame_expr(lo)));
            self.i("lda", Mode::Imm(w(n as i64 - 1)));
            self.i("phb", Mode::Implied);
            self.i("mvn", Mode::Move(Expr::Num(0x00), Expr::Num(0x7e)));
            self.i("plb", Mode::Implied);
            self.i("tsc", Mode::Implied);
            self.i("clc", Mode::Implied);
            self.i("adc", Mode::Imm(w(n as i64)));
            self.i("tcs", Mode::Implied);
        }
        self.forget();
    }

    fn gen_abi_call(&mut self, dst: Option<VReg>, callee: &Callee, args: &[Operand], arg_tys: &[IrTy], sret: Option<&Addr>) {
        // 816-tcc ABI: push right to left; a struct goes on the stack whole.
        // The call's own argument kinds (from the callee's type) cover
        // indirect calls too.
        let kinds: Vec<ParamKind> = self.call_kinds.clone();
        let dynf = self.dynf.is_some();
        if dynf {
            // The foreign code runs with D = 0: keep this frame's D under
            // the arguments.
            self.i("phd", Mode::Implied);
        }
        let pushed = self.push_call_args(args, arg_tys, &kinds, sret);
        match callee {
            Callee::Direct(n) => {
                if dynf {
                    self.i("pea", Mode::Abs(Expr::Num(0)));
                    self.i("pld", Mode::Implied);
                }
                self.i("jsl", Mode::Label(n.clone()))
            }
            Callee::Indirect(o) => {
                for k in 0..2 {
                    self.acc = None;
                    let s = self.src(o, k);
                    if s == Src::InA {
                        self.errors.push("indirect call target in A".into());
                    }
                    self.op_src("lda", &s);
                    // The helper reads the target at $1c with D = 0.
                    if dynf {
                        self.i("sta", Mode::Abs(Expr::Num((SCRATCH_PTR + 2 * k as u8) as i64)));
                    } else {
                        self.i("sta", Mode::Dp(SCRATCH_PTR + 2 * k as u8));
                    }
                }
                if dynf {
                    self.i("pea", Mode::Abs(Expr::Num(0)));
                    self.i("pld", Mode::Implied);
                }
                self.helpers.insert(Helper::JslR10);
                let name = self.mi.helper_name(Helper::JslR10);
                self.i("jsl", Mode::Label(name));
            }
        }
        self.forget();
        if dynf {
            // Results out of tcc__r0/r0h/r1 while D is still 0, the
            // arguments popped, this frame's D back, then the stores.
            let t = dst.map(|d| self.f.ty(d));
            if let Some(t) = t {
                self.i("lda", Mode::Dp(0));
                if self.width(t) == 2 {
                    self.i("ldx", Mode::Dp(if t == IrTy::I32 { 4 } else { 2 }));
                }
            }
            self.pop_args(pushed, t.is_some());
            self.i("pld", Mode::Implied);
            self.forget();
            if let (Some(d), Some(t)) = (dst, t) {
                self.sta_reg(d, 0);
                if self.width(t) == 2 {
                    self.stx_reg(d, 1);
                }
            }
            return;
        }
        self.pop_args(pushed, false);
        self.yv = None;
        self.acc = None;
        if let Some(d) = dst {
            let t = self.f.ty(d);
            // 816-tcc returns a 32-bit integer's high word in tcc__r1.
            let src = |k: u32| if k == 1 && t == IrTy::I32 { 4u8 } else { 2 * k as u8 };
            let mut order: Vec<u32> = (0..self.width(t)).collect();
            // A result homed where its own high word arrives ($02 for a
            // pointer, $04 for a long) takes the high word first.
            if order.len() == 2 && self.home(d) == Home::Dp(src(1)) {
                order.reverse();
            }
            for k in order {
                self.i("lda", Mode::Dp(src(k)));
                self.acc = None;
                self.sta_reg(d, k);
            }
            self.flags_a = true;
        }
    }

    /// Pops `n` bytes of call arguments, keeping A (and X) when `keep_a`.
    fn pop_args(&mut self, n: u32, keep_a: bool) {
        match n {
            0 => {}
            2 | 4 => {
                for _ in 0..n / 2 {
                    self.i("ply", Mode::Implied);
                }
            }
            n => {
                if keep_a {
                    self.i("tay", Mode::Implied);
                }
                self.i("tsc", Mode::Implied);
                self.i("clc", Mode::Implied);
                self.i("adc", Mode::Imm(w(n as i64)));
                self.i("tcs", Mode::Implied);
                if keep_a {
                    self.i("tya", Mode::Implied);
                }
            }
        }
        self.yv = None;
    }

    /// Pushes a call's arguments in the 816-tcc layout (right to left, a
    /// struct whole, an 8-bit value as one byte, the hidden result pointer
    /// last); returns the bytes pushed.
    fn push_call_args(&mut self, args: &[Operand], arg_tys: &[IrTy], kinds: &[ParamKind], sret: Option<&Addr>) -> u32 {
        let mut pushed = 0u32;
        let byte = |i: usize| match args.get(i) {
            Some(Operand::Imm(v)) if arg_tys.get(i) == Some(&IrTy::I8) && !matches!(kinds.get(i), Some(ParamKind::Aggregate(_))) => Some(v & 0xff),
            _ => None,
        };
        let mut with_next = false;
        for (i, a) in args.iter().enumerate().rev() {
            // Two constant bytes side by side: `pea`.
            if std::mem::take(&mut with_next) {
                continue;
            }
            if let (Some(high), Some(low)) = (byte(i), i.checked_sub(1).and_then(byte)) {
                self.i("pea", Mode::Abs(Expr::Num(high << 8 | low)));
                pushed += 2;
                with_next = true;
                continue;
            }
            if let Some(ParamKind::Aggregate(n)) = kinds.get(i) {
                let n = *n;
                let addr = match a {
                    Operand::Reg(r) => Addr { base: Base::Reg(*r), offset: 0, index: None, place: Place::default() },
                    Operand::Global(g, o) => Addr { base: Base::Global(g.clone()), offset: *o, index: None, place: Place::default() },
                    Operand::Slot(sl, o) => Addr { base: Base::Slot(*sl), offset: *o, index: None, place: Place::default() },
                    Operand::Imm(v) => Addr { base: Base::Abs(*v as u32), offset: 0, index: None, place: Place::default() },
                };
                self.addr_to_dp(&addr, SCRATCH_PTR2);
                self.i("tsc", Mode::Implied);
                self.i("sec", Mode::Implied);
                self.i("sbc", Mode::Imm(w(n as i64)));
                self.i("tcs", Mode::Implied);
                // Copy into the reserved area through a long pointer to it
                // ($1c: S+1, bank 0): `sta n,s` offsets stop at 255.
                self.i("inc", Mode::Acc);
                self.i("sta", Mode::Dp(SCRATCH_PTR));
                self.i("stz", Mode::Dp(SCRATCH_PTR + 2));
                let mut k = 0;
                while k < n {
                    self.i("ldy", Mode::Imm(w(k as i64)));
                    if n - k == 1 {
                        self.begin8();
                        self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
                        self.i("sta", Mode::DpIndLongY(SCRATCH_PTR));
                        self.end8();
                    } else {
                        self.i("lda", Mode::DpIndLongY(SCRATCH_PTR2));
                        self.i("sta", Mode::DpIndLongY(SCRATCH_PTR));
                    }
                    k += 2;
                }
                self.forget();
                pushed += n;
                continue;
            }
            let t = arg_tys.get(i).copied().unwrap_or(IrTy::I16);
            match t {
                IrTy::I8 => {
                    // A byte from direct page, absolute memory or an
                    // immediate loads in 8-bit mode, so consecutive byte
                    // arguments share one sep (the rep comes lazily).
                    match self.src(a, 0) {
                        s @ (Src::Dp(_) | Src::Abs(_) | Src::Imm(_)) if !self.fwd(a) && BATCH8 => {
                            self.begin8();
                            self.op_src("lda", &s);
                            self.i("pha", Mode::Implied);
                            self.end8();
                            self.acc = None;
                        }
                        Src::Mem(r, _) => {
                            let addr = self.al.folded[r.0 as usize].clone().unwrap();
                            let p = self.place(&addr, false);
                            self.begin8();
                            self.mem_op("lda", &p, 0);
                            self.i("pha", Mode::Implied);
                            self.end8();
                            self.acc = None;
                        }
                        _ => {
                            self.lda(a, 0);
                            self.begin8();
                            self.i("pha", Mode::Implied);
                            self.end8();
                        }
                    }
                    pushed += 1;
                }
                _ => {
                    for k in (0..self.width(t)).rev() {
                        match self.src(a, k) {
                            Src::Imm(e) => self.i("pea", Mode::Abs(e)),
                            Src::Dp(d) => self.i("pei", Mode::DpInd(d)),
                            _ => {
                                self.lda(a, k);
                                self.i("pha", Mode::Implied);
                            }
                        }
                        pushed += 2;
                    }
                }
            }
        }
        if let Some(sa) = sret {
            self.addr_to_dp(sa, SCRATCH_PTR2);
            self.i("pei", Mode::DpInd(SCRATCH_PTR2 + 2));
            self.i("pei", Mode::DpInd(SCRATCH_PTR2));
            pushed += 4;
        }
        pushed
    }

    fn sta_reg_after_call(&mut self, d: VReg, k: u32) {
        self.sta_reg(d, k);
    }

    // ------------------------------------------------------------------ terminators

    fn jump(&mut self, b: BlockId) {
        if self.next_block() == Some(b) {
            return;
        }
        let l = self.block_label(b);
        self.i("bra", Mode::Label(l));
    }

    fn gen_term(&mut self, t: &Term) {
        match t {
            Term::Jmp(b) => self.jump(*b),
            Term::Br { cond, t, f } => {
                let ty = match cond {
                    Operand::Reg(r) => self.f.ty(*r),
                    _ => IrTy::I16,
                };
                self.branch(Cond::Ne, ty, cond, &Operand::Imm(0), *t, *f);
            }
            Term::BrCmp { cc, ty, a, b, t, f } => self.branch(*cc, *ty, a, b, *t, *f),
            Term::Switch { val, ty, cases, default } => self.gen_switch(val, *ty, cases, *default),
            Term::Ret(v) if self.dynf.is_some() => {
                let size = self.dynf.unwrap();
                let t = self.f.ret.unwrap_or(IrTy::I16);
                if let Some(v) = v {
                    if self.width(t) == 2 {
                        match self.src(v, 1) {
                            Src::Imm(e) => self.i("ldx", Mode::Imm(e)),
                            Src::Dp(d) => self.i("ldx", Mode::Dp(d)),
                            _ => {
                                self.lda(v, 1);
                                self.i("tax", Mode::Implied);
                            }
                        }
                    }
                    self.lda(v, 0);
                    self.i("tay", Mode::Implied);
                }
                self.i("tsc", Mode::Implied);
                self.i("clc", Mode::Implied);
                self.i("adc", Mode::Imm(w(size as i64)));
                self.i("tcs", Mode::Implied);
                self.i("pld", Mode::Implied);
                if v.is_some() {
                    self.i("tya", Mode::Implied);
                }
                self.i("rtl", Mode::Implied);
                self.forget();
            }
            Term::Ret(v) => {
                let exported = self.mi.funcs.get(&self.f.name).is_some_and(|i| i.has_abi_entry);
                if let Some(v) = v {
                    let t = self.f.ret.unwrap_or(IrTy::I16);
                    if self.width(t) == 2 {
                        let high = Self::val_of(v, 1);
                        match self.src(v, 1) {
                            _ if high.is_some() && self.xv == high => {}
                            Src::Imm(e) => self.i("ldx", Mode::Imm(e)),
                            Src::Dp(d) => self.i("ldx", Mode::Dp(d)),
                            Src::Abs(e) => self.i("ldx", Mode::Abs(e)),
                            _ => {
                                self.lda(v, 1);
                                self.i("tax", Mode::Implied);
                            }
                        }
                    }
                    // Both words are read before either result register is
                    // written (the value may live in $00-$07 itself).
                    self.lda(v, 0);
                    if self.width(t) == 2 && exported {
                        // 816-tcc: a pointer's bank in tcc__r0h ($02), a
                        // 32-bit integer's high word in tcc__r1 ($04).
                        self.i("sta", Mode::Dp(0));
                        self.i("stx", Mode::Dp(if t == IrTy::I32 { 4 } else { 2 }));
                    }
                    if t == IrTy::I8 {
                        // Callers through the 816-tcc ABI read the low byte;
                        // internal callers only the low byte too.
                    }
                    if exported && self.width(t) == 1 {
                        self.i("sta", Mode::Dp(0));
                    }
                }
                self.i("rtl", Mode::Implied);
            }
            Term::Unreachable => {
                self.i("rtl", Mode::Implied);
            }
        }
    }

    /// Branches to t if `a cc b`, else to f, falling through when possible.
    fn branch(&mut self, cc: Cond, ty: IrTy, a: &Operand, b: &Operand, t: BlockId, f: BlockId) {
        let next = self.next_block();
        let (lt, lf) = (self.block_label(t), self.block_label(f));
        if next == Some(t) {
            // Branch to f when the condition fails.
            let nl = lf.clone();
            self.cond_branch(cc.negate(), ty, a, b, &nl, &lt);
        } else {
            self.cond_branch(cc, ty, a, b, &lt, &lf);
            if next != Some(f) {
                self.i("bra", Mode::Label(lf));
            }
        }
    }

    /// Emits a compare that jumps to `lt` when `a cc b`; otherwise falls to
    /// the following code (which the caller arranges to be `lf`). `fall` is
    /// the label that follows, if known.
    fn cond_branch(&mut self, cc: Cond, ty: IrTy, a: &Operand, b: &Operand, lt: &str, lf: &str) {
        let lt = lt.to_string();
        let lf = lf.to_string();
        match ty {
            IrTy::Ptr | IrTy::I32 => return self.cond_branch_wide(cc, ty, a, b, &lt, &lf),
            _ => {}
        }
        let (mut a, mut b, mut cc) = (a.clone(), b.clone(), cc);
        if self.fwd(&b) {
            std::mem::swap(&mut a, &mut b);
            cc = cc.swap();
        }
        // Constants on the left go right.
        if a.imm().is_some() && b.imm().is_none() {
            std::mem::swap(&mut a, &mut b);
            cc = cc.swap();
        }
        // 8-bit operands whose high bytes are known zero compare in 16 bits.
        let eight = ty == IrTy::I8 && !(self.is_clean8(&a) && (b.imm().is_some() || self.is_clean8(&b)) && !cc.is_signed());
        let bi = b.imm().map(|v| if eight { v & 0xff } else { v & 0xffff });
        // Compare with zero: flags from a load.
        if bi == Some(0) && !eight {
            let v = Self::val_of(&a, 0);
            // (`dex` has set them for X.)
            let step = match self.lines.last() {
                Some(Line::Inst { mnem: "inx" | "dex", .. }) => Some(Src::X),
                Some(Line::Inst { mnem: "iny" | "dey", .. }) => Some(Src::Y),
                _ => None,
            };
            let index = step.is_some() && !self.fwd(&a) && step == Some(self.src(&a, 0));
            if !(self.acc == v && v.is_some() && self.flags_a || index) {
                if self.acc == v && v.is_some() || self.fwd(&a) {
                    // In A but flags stale.
                    self.i("cmp", Mode::Imm(w(0)));
                } else {
                    self.acc = None;
                    self.lda(&a, 0);
                }
            }
            match cc {
                Cond::Eq | Cond::LeU => self.i("beq", Mode::Label(lt)),
                Cond::Ne | Cond::GtU => self.i("bne", Mode::Label(lt)),
                Cond::LtS => self.i("bmi", Mode::Label(lt)),
                Cond::GeS => self.i("bpl", Mode::Label(lt)),
                Cond::GtS => {
                    self.i("beq", Mode::Label(lf));
                    self.i("bpl", Mode::Label(lt));
                }
                Cond::LeS => {
                    self.i("beq", Mode::Label(lt.clone()));
                    self.i("bmi", Mode::Label(lt));
                }
                Cond::LtU => {} // never
                Cond::GeU => self.i("bra", Mode::Label(lt)),
            }
            return;
        }
        // A byte against a constant: cleared of its high byte (and with the
        // sign bit flipped for a signed comparison) it compares as a word, for
        // less than a change to 8 bits and back.
        if let (true, Some(k)) = (eight, bi) {
            self.lda(&a, 0);
            let (mut k, mut cc) = (k, cc);
            // The sign alone is a bit.
            if matches!((cc, k), (Cond::LtS | Cond::GeS, 0) | (Cond::GtS | Cond::LeS, 0xff)) {
                self.i("bit", Mode::Imm(w(0x80)));
                self.i(if matches!(cc, Cond::LtS | Cond::LeS) { "bne" } else { "beq" }, Mode::Label(lt));
                return;
            }
            if cc.is_signed() {
                self.i("eor", Mode::Imm(w(0x80)));
                k ^= 0x80;
                cc = match cc {
                    Cond::LtS => Cond::LtU,
                    Cond::LeS => Cond::LeU,
                    Cond::GtS => Cond::GtU,
                    _ => Cond::GeU,
                };
            }
            self.i("and", Mode::Imm(w(0xff)));
            self.acc = None;
            if matches!(cc, Cond::GtU | Cond::LeU) {
                k += 1;
                cc = if cc == Cond::GtU { Cond::GeU } else { Cond::LtU };
            }
            if k != 0 || !matches!(cc, Cond::Eq | Cond::Ne) {
                self.i("cmp", Mode::Imm(w(k)));
            }
            self.flags_a = false;
            self.emit_cc_branch(cc, &lt, &lf);
            return;
        }
        if eight && matches!(cc, Cond::GtS | Cond::LeS) {
            // Normalise to lt/ge: a > k == a >= k+1; otherwise swap operands.
            match bi {
                Some(k) if (k as i8) < 127 => {
                    let k1 = ((k as i8) as i64 + 1) & 0xff;
                    let c2 = if cc == Cond::GtS { Cond::GeS } else { Cond::LtS };
                    return self.cond_branch(c2, ty, &a, &Operand::Imm(k1), &lt, &lf);
                }
                Some(_) => {
                    // a > 127 never; a <= 127 always.
                    if cc == Cond::LeS {
                        self.i("bra", Mode::Label(lt));
                    }
                    return;
                }
                None => {
                    if self.fwd(&a) {
                        // a - b - 1 is not negative if a > b.
                        self.lda(&a, 0);
                        self.begin8();
                        self.i("clc", Mode::Implied);
                        let s = self.src(&b, 0);
                        self.op_src("sbc", &s);
                        let skip = self.fresh();
                        self.i("bvc", Mode::Label(skip.clone()));
                        self.i8("eor", Mode::Imm(Expr::Num(0x80)));
                        self.label(skip);
                        self.end8();
                        self.acc = None;
                        self.flags_a = false;
                        self.emit_cc_branch(if cc == Cond::GtS { Cond::GeS } else { Cond::LtS }, &lt, &lf);
                        return;
                    }
                    return self.cond_branch(cc.swap(), ty, &b, &a, &lt, &lf);
                }
            }
        }
        // Two bytes are equal if no bit of them differs: no change to 8 bits.
        if eight && matches!(cc, Cond::Eq | Cond::Ne) {
            self.lda(&a, 0);
            let sb = self.src(&b, 0);
            self.op_src("eor", &sb);
            self.i("and", Mode::Imm(w(0xff)));
            self.acc = None;
            self.flags_a = false;
            self.emit_cc_branch(cc, &lt, &lf);
            return;
        }
        if eight {
            self.lda(&a, 0);
            self.begin8();
            if cc.is_signed() {
                self.signed_cmp8(&b);
            } else {
                match self.src(&b, 0) {
                    Src::Imm(Expr::Num(n)) => self.i8("cmp", Mode::Imm(Expr::Num(n & 0xff))),
                    s => self.op_src("cmp", &s),
                }
            }
            self.end8();
            self.flags_a = false;
            self.emit_cc_branch(cc, &lt, &lf);
            return;
        }
        // Of two small numbers the difference has the sign it should have.
        if cc.is_signed() && self.small(&a, &b) {
            let (mut a, mut b, mut cc) = (a, b, cc);
            match (cc, bi) {
                (Cond::GtS | Cond::LeS, Some(k)) => {
                    b = Operand::Imm((k + 1) & 0xffff);
                    cc = if cc == Cond::GtS { Cond::GeS } else { Cond::LtS };
                }
                (Cond::GtS | Cond::LeS, None) if !self.fwd(&a) => {
                    std::mem::swap(&mut a, &mut b);
                    cc = cc.swap();
                }
                _ => {}
            }
            if b.imm() == Some(0) {
                return self.cond_branch(cc, ty, &a, &b, &lt, &lf);
            }
            self.lda(&a, 0);
            let s = self.src(&b, 0);
            self.op_src("cmp", &s);
            self.flags_a = false;
            match cc {
                Cond::GtS => self.i("beq", Mode::Label(lf)),
                Cond::LeS => self.i("beq", Mode::Label(lt.clone())),
                _ => {}
            }
            self.i(if matches!(cc, Cond::LtS | Cond::LeS) { "bmi" } else { "bpl" }, Mode::Label(lt));
            return;
        }
        if cc.is_signed() {
            if let Some(k) = bi {
                // Flip the sign bits and compare unsigned.
                self.lda(&a, 0);
                self.i("eor", Mode::Imm(w(0x8000)));
                self.acc = None;
                self.i("cmp", Mode::Imm(w(k ^ 0x8000)));
                self.flags_a = false;
                let ucc = match cc {
                    Cond::LtS => Cond::LtU,
                    Cond::LeS => Cond::LeU,
                    Cond::GtS => Cond::GtU,
                    _ => Cond::GeU,
                };
                self.emit_cc_branch(ucc, &lt, &lf);
                return;
            }
            // General: a - b with the overflow fix; Gt/Le swap operands when
            // `a` is not already in A.
            let (x, y, c2) = if matches!(cc, Cond::GtS | Cond::LeS) && !self.fwd(&a) { (b.clone(), a.clone(), cc.swap()) } else { (a.clone(), b.clone(), cc) };
            if matches!(c2, Cond::GtS | Cond::LeS) {
                // x - y - 1, by a carry that is clear, is not negative if x > y.
                self.lda(&x, 0);
                self.i("clc", Mode::Implied);
                let s = self.src(&y, 0);
                self.op_src("sbc", &s);
                self.signed_fix_and_branch(if c2 == Cond::GtS { Cond::GeS } else { Cond::LtS }, &lt, &lf);
                return;
            }
            self.lda(&x, 0);
            self.i("sec", Mode::Implied);
            let s = self.src(&y, 0);
            self.op_src("sbc", &s);
            self.signed_fix_and_branch(c2, &lt, &lf);
            return;
        }
        // Unsigned and equality; an index-register operand compares with
        // cpx/cpy.
        let copy = Self::val_of(&a, 0).filter(|v| matches!(v, Val::Reg(..)) && self.acc.as_ref() != Some(v));
        let in_x = self.src(&a, 0) == Src::X || copy.is_some() && self.xv == copy;
        let in_y = self.src(&a, 0) == Src::Y || copy.is_some() && self.yv == copy;
        if (in_x || in_y) && !self.fwd(&b) {
            let bs = self.src(&b, 0);
            if matches!(bs, Src::Imm(_) | Src::Dp(_) | Src::Abs(_)) {
                let m = if in_x { "cpx" } else { "cpy" };
                if let (Some(k), Cond::GtU | Cond::LeU) = (bi, cc) {
                    if k < 0xffff {
                        self.i(m, Mode::Imm(w(k + 1)));
                        self.emit_cc_branch(if cc == Cond::GtU { Cond::GeU } else { Cond::LtU }, &lt, &lf);
                        return;
                    }
                }
                self.op_src(m, &bs);
                self.emit_cc_branch(cc, &lt, &lf);
                return;
            }
        }
        // The other one is in an index register.
        let index = |s: &Src| match s {
            Src::X => Some("cpx"),
            Src::Y => Some("cpy"),
            _ => None,
        };
        if let (Some(m), None) = (index(&self.src(&b, 0)), index(&self.src(&a, 0))) {
            let s = self.src(&a, 0);
            if !self.fwd(&a) && matches!(s, Src::Dp(_) | Src::Abs(_)) {
                self.op_src(m, &s);
                self.flags_a = false;
                self.emit_cc_branch(cc.swap(), &lt, &lf);
                return;
            }
            if matches!(cc, Cond::GtU | Cond::LeU) {
                self.lda(&a, 0);
                self.i("sta", Mode::Dp(SCRATCH_WORD));
                self.i(m, Mode::Dp(SCRATCH_WORD));
                self.flags_a = false;
                self.emit_cc_branch(cc.swap(), &lt, &lf);
                return;
            }
        }
        self.lda(&a, 0);
        if let (Some(k), Cond::GtU | Cond::LeU) = (bi, cc) {
            if k < 0xffff {
                self.i("cmp", Mode::Imm(w(k + 1)));
                self.flags_a = false;
                self.emit_cc_branch(if cc == Cond::GtU { Cond::GeU } else { Cond::LtU }, &lt, &lf);
                return;
            }
        }
        let s = self.src(&b, 0);
        self.op_src("cmp", &s);
        self.flags_a = false;
        self.emit_cc_branch(cc, &lt, &lf);
    }

    /// Neither's distance from the other can be more than a word holds.
    fn small(&self, a: &Operand, b: &Operand) -> bool {
        let most = |o| crate::analysis::magnitude_of_operand(o, &self.around.most);
        let (a, b) = (most(a), most(b));
        a.max(b) <= 14 && a.min(b) <= 13
    }

    fn signed_cmp8(&mut self, b: &Operand) {
        // In 8-bit mode: A - b with overflow fix-up; leaves N meaning "less".
        self.i("sec", Mode::Implied);
        match self.src(b, 0) {
            Src::Imm(Expr::Num(n)) => self.i8("sbc", Mode::Imm(Expr::Num(n & 0xff))),
            s => self.op_src("sbc", &s),
        }
        let skip = self.fresh();
        self.i("bvc", Mode::Label(skip.clone()));
        self.i8("eor", Mode::Imm(Expr::Num(0x80)));
        self.label(skip);
        self.acc = None;
    }

    /// After `a - b` in A: N = (a < b) signed; Z = (a == b) before the fix.
    fn signed_fix_and_branch(&mut self, cc: Cond, lt: &str, lf: &str) {
        self.acc = None;
        self.flags_a = false;
        match cc {
            Cond::LtS | Cond::GeS => {
                let skip = self.fresh();
                self.i("bvc", Mode::Label(skip.clone()));
                self.i("eor", Mode::Imm(w(0x8000)));
                self.label(skip);
                self.i(if cc == Cond::LtS { "bmi" } else { "bpl" }, Mode::Label(lt.to_string()));
            }
            Cond::GtS | Cond::LeS => {
                // Needs Z too: a == b first.
                let skip = self.fresh();
                if cc == Cond::GtS {
                    self.i("beq", Mode::Label(lf.to_string()));
                } else {
                    self.i("beq", Mode::Label(lt.to_string()));
                }
                self.i("bvc", Mode::Label(skip.clone()));
                self.i("eor", Mode::Imm(w(0x8000)));
                self.label(skip);
                self.i(if cc == Cond::GtS { "bpl" } else { "bmi" }, Mode::Label(lt.to_string()));
            }
            _ => {}
        }
    }

    /// Branch on the flags of a `cmp` (unsigned/equality semantics; signed
    /// conditions here mean the 8-bit path already folded the sign).
    fn emit_cc_branch(&mut self, cc: Cond, lt: &str, lf: &str) {
        let lt = lt.to_string();
        match cc {
            Cond::Eq => self.i("beq", Mode::Label(lt)),
            Cond::Ne => self.i("bne", Mode::Label(lt)),
            Cond::LtU => self.i("bcc", Mode::Label(lt)),
            Cond::GeU => self.i("bcs", Mode::Label(lt)),
            Cond::GtU => {
                self.i("beq", Mode::Label(lf.to_string()));
                self.i("bcs", Mode::Label(lt));
            }
            Cond::LeU => {
                self.i("bcc", Mode::Label(lt.clone()));
                self.i("beq", Mode::Label(lt));
            }
            // 8-bit signed: after sbc/bvc/eor, N = less.
            Cond::LtS => self.i("bmi", Mode::Label(lt)),
            Cond::GeS => self.i("bpl", Mode::Label(lt)),
            Cond::GtS | Cond::LeS => {
                // 8-bit signed Gt/Le: fall back to Lt/Ge with swapped sense
                // is not possible here; handled by the caller swapping.
                self.errors.push("8-bit signed gt/le".into());
            }
        }
    }

    fn cond_branch_wide(&mut self, cc: Cond, ty: IrTy, a: &Operand, b: &Operand, lt: &str, lf: &str) {
        let lt = lt.to_string();
        let lf = lf.to_string();
        let zero = b.imm() == Some(0);
        if matches!(cc, Cond::Eq | Cond::Ne) {
            if zero {
                // Of a pointer's high word only the bank counts.
                let first = if ty == IrTy::Ptr { 1 } else { 0 };
                self.lda(a, first);
                if ty == IrTy::Ptr {
                    self.i("and", Mode::Imm(w(0xff)));
                }
                self.acc = None;
                let s = self.src(a, 1 - first);
                self.op_src("ora", &s);
                self.acc = None;
                self.i(if cc == Cond::Eq { "beq" } else { "bne" }, Mode::Label(lt));
                return;
            }
            self.lda(a, 0);
            let s = self.src(b, 0);
            self.op_src("cmp", &s);
            self.i("bne", Mode::Label(if cc == Cond::Eq { lf.clone() } else { lt.clone() }));
            self.acc = None;
            let s = self.src(a, 1);
            self.op_src("lda", &s);
            let s = self.src(b, 1);
            if ty == IrTy::Ptr {
                self.op_src("eor", &s);
                self.i("and", Mode::Imm(w(0xff)));
            } else {
                self.op_src("cmp", &s);
            }
            self.i(if cc == Cond::Eq { "beq" } else { "bne" }, Mode::Label(lt));
            return;
        }
        if ty == IrTy::Ptr {
            // Relational pointer compares: low word, unsigned.
            let c = match cc {
                Cond::LtS => Cond::LtU,
                Cond::LeS => Cond::LeU,
                Cond::GtS => Cond::GtU,
                Cond::GeS => Cond::GeU,
                c => c,
            };
            return self.cond_branch(c, IrTy::I16, a, b, &lt, &lf);
        }
        if a.imm().is_some() && b.imm().is_none() {
            return self.cond_branch_wide(cc.swap(), ty, b, a, &lt, &lf);
        }
        if let Some(k) = b.imm().filter(|_| a.imm().is_none()) {
            let top = if cc.is_signed() { 0x7fff_ffff } else { 0xffff_ffff };
            let k = k & 0xffff_ffff;
            let (cc, k) = match cc {
                Cond::GtS if k != top => (Cond::GeS, (k + 1) & 0xffff_ffff),
                Cond::GtU if k != top => (Cond::GeU, k + 1),
                Cond::LeS if k != top => (Cond::LtS, (k + 1) & 0xffff_ffff),
                Cond::LeU if k != top => (Cond::LtU, k + 1),
                c => (c, k),
            };
            if matches!(cc, Cond::LtS | Cond::GeS | Cond::LtU | Cond::GeU) && (cc.is_signed() || k != 0) && self.branch_by_high_word(cc, a, k, &lt, &lf) {
                return;
            }
        }
        // 32-bit relational: a full subtract; Gt/Le by swapping operands.
        let (x, y, c) = match cc {
            Cond::GtS | Cond::LeS | Cond::GtU | Cond::LeU => (b.clone(), a.clone(), cc.swap()),
            _ => (a.clone(), b.clone(), cc),
        };
        self.acc = None;
        let s = self.src(&x, 0);
        self.op_src("lda", &s);
        let s = self.src(&y, 0);
        self.op_src("cmp", &s);
        let s = self.src(&x, 1);
        self.op_src("lda", &s);
        let s = self.src(&y, 1);
        self.op_src("sbc", &s);
        self.acc = None;
        self.flags_a = false;
        match c {
            Cond::LtU => self.i("bcc", Mode::Label(lt)),
            Cond::GeU => self.i("bcs", Mode::Label(lt)),
            Cond::LtS | Cond::GeS => {
                let skip = self.fresh();
                self.i("bvc", Mode::Label(skip.clone()));
                self.i("eor", Mode::Imm(w(0x8000)));
                self.label(skip);
                self.i(if c == Cond::LtS { "bmi" } else { "bpl" }, Mode::Label(lt));
            }
            _ => unreachable!(),
        }
    }

    /// `a < k` or `a >= k`, 32 bits, where the high word decides alone or with
    /// a look at whether the low one is 0.
    fn branch_by_high_word(&mut self, cc: Cond, a: &Operand, k: i64, lt: &str, lf: &str) -> bool {
        let (less, high) = (matches!(cc, Cond::LtS | Cond::LtU), k >> 16);
        if cc.is_signed() && k == 1 {
            // (Not above 0; above 0.)
            self.lda_flags(a, 1);
            self.i("bmi", Mode::Label(if less { lt } else { lf }.to_string()));
            let s = self.src(a, 0);
            self.op_src("ora", &s);
            self.acc = None;
            self.i(if less { "beq" } else { "bne" }, Mode::Label(lt.to_string()));
            return true;
        }
        if k & 0xffff != 0 {
            return false;
        }
        if cc.is_signed() && high == 0 {
            self.lda_flags(a, 1);
            self.i(if less { "bmi" } else { "bpl" }, Mode::Label(lt.to_string()));
            return true;
        }
        self.lda(a, 1);
        let mut high = high;
        if cc.is_signed() {
            self.i("eor", Mode::Imm(w(0x8000)));
            self.acc = None;
            high ^= 0x8000;
        }
        self.i("cmp", Mode::Imm(w(high)));
        self.flags_a = false;
        self.i(if less { "bcc" } else { "bcs" }, Mode::Label(lt.to_string()));
        true
    }

    /// A = word k of the operand, with N and Z by it.
    fn lda_flags(&mut self, o: &Operand, k: u32) {
        self.lda(o, k);
        if !self.flags_a {
            self.i("cmp", Mode::Imm(w(0)));
            self.flags_a = true;
        }
    }

    fn gen_switch(&mut self, val: &Operand, ty: IrTy, cases: &[(i64, BlockId)], default: BlockId) {
        let mut cs: Vec<(i64, BlockId)> = cases.iter().map(|(v, b)| (ty.zext(*v), *b)).collect();
        cs.sort();
        let ld = self.block_label(default);
        if cs.is_empty() {
            self.jump(default);
            return;
        }
        let (min, max) = (cs[0].0, cs[cs.len() - 1].0);
        let span = max - min + 1;
        self.lda(val, 0);
        if ty == IrTy::I8 {
            self.i("and", Mode::Imm(w(0xff)));
            self.acc = None;
        }
        if cs.len() >= 4 && span <= 3 * cs.len() as i64 + 4 && span < 256 {
            // Jump table.
            if min != 0 {
                self.i("sec", Mode::Implied);
                self.i("sbc", Mode::Imm(w(min)));
            }
            self.i("cmp", Mode::Imm(w(span)));
            let inside = self.fresh();
            self.i("bcc", Mode::Label(inside.clone()));
            self.i("jmp", Mode::Label(ld.clone()));
            self.label(inside);
            let table = self.fresh();
            self.i("asl", Mode::Acc);
            self.i("tax", Mode::Implied);
            self.i("jmp", Mode::AbsIndX(Expr::Sym(table.clone(), 0)));
            self.label(table);
            let mut entries = Vec::new();
            for v in min..=max {
                let b = cs.iter().find(|c| c.0 == v).map(|c| c.1).unwrap_or(default);
                entries.push(self.block_label(b));
            }
            // Table labels are code-bank addresses (jmp (abs,x) reads the
            // program bank).
            for chunk in entries.chunks(8) {
                self.ensure16();
                self.lines.push(Line::Data(format!("  .dw {}", chunk.join(", ")), 2 * chunk.len() as u32));
            }
            self.forget();
            return;
        }
        for (v, b) in &cs {
            self.i("cmp", Mode::Imm(w(*v)));
            let l = self.block_label(*b);
            self.i("beq", Mode::Label(l));
        }
        self.flags_a = false;
        self.jump(default);
    }
}

pub fn reachable(f: &Func) -> Vec<bool> {
    let mut seen = vec![false; f.blocks.len()];
    let mut stack = vec![0usize];
    while let Some(b) = stack.pop() {
        if seen[b] {
            continue;
        }
        seen[b] = true;
        for s in f.blocks[b].term.succs() {
            stack.push(s.0 as usize);
        }
    }
    seen
}

/// How blocks are ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Order {
    /// As numbered.
    #[default]
    Numbers,
    /// A loop is done before what is outside it goes on, ...
    Loops,
    /// ... and a block is followed by one of its own loop if there is one, ...
    Inside,
    /// ... or a loop is not left at all as long as there are more.
    Whole,
}

impl Order {
    pub const ALL: [Order; 4] = [Order::Numbers, Order::Loops, Order::Inside, Order::Whole];
}

/// Block order: greedy traces so a block's preferred successor follows it
/// (the taken side of a two-way branch is the one not placed yet, so loop
/// latches fall out of the loop and `if` bodies fall through).
pub fn layout(f: &Func, reach: &[bool], by: Order) -> Vec<usize> {
    let n = f.blocks.len();
    let mut placed = vec![false; n];
    let mut order = Vec::new();
    let preds = f.preds();
    let loops = if by == Order::Numbers { vec![] } else { crate::analysis::loops(f) };
    let mut around: Vec<Vec<usize>> = vec![vec![]; n];
    loops.iter().enumerate().for_each(|(l, body)| body.iter().for_each(|&b| around[b].push(l)));
    let mut start = Some(0);
    while let Some(first) = start {
        let mut b = first;
        loop {
            placed[b] = true;
            order.push(b);
            let left = |c: &BlockId| by == Order::Inside && around[b].first().is_some_and(|&l| !loops[l].contains(&(c.0 as usize)));
            let next = match &f.blocks[b].term {
                Term::Jmp(t) => Some(*t),
                Term::Br { t, f: fb, .. } | Term::BrCmp { t, f: fb, .. } => {
                    // Prefer the successor with no other unplaced
                    // predecessor, then the true side.
                    let cands = [*t, *fb];
                    let open = |c: &BlockId| preds[c.0 as usize].iter().filter(|p| !placed[p.0 as usize]).count();
                    cands.iter().copied().filter(|c| !placed[c.0 as usize]).min_by_key(|c| (left(c), open(c)))
                }
                _ => None,
            };
            // A join block waits until its earlier predecessors (the other
            // arm of an if) are placed, so both arms reach it with short
            // branches.
            let next = next.map(|c| c.0 as usize).filter(|&c| preds[c].iter().all(|p| placed[p.0 as usize] || p.0 as usize >= c || p.0 as usize == b));
            let done = |l: &usize| loops[*l].iter().all(|&x| placed[x] || !reach[x]);
            let next = next.filter(|c| by != Order::Whole || around[b].iter().all(|l| loops[*l].contains(c) || done(l)));
            match next {
                Some(c) if !placed[c] && reach[c] => b = c,
                _ => break,
            }
        }
        let open = |b: &usize| !placed[*b] && reach[*b];
        let near = around[b].iter().find_map(|&l| loops[l].iter().copied().filter(open).min());
        start = near.or_else(|| (0..n).find(open));
    }
    order
}
