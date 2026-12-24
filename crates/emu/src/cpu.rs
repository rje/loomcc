//! The WDC 65816 core. It performs one bus access or internal cycle at a
//! time through [`Bus`], so clock counts follow from the bus's speeds.
//! Checked against the SingleStepTests 65816 vectors (tests/single_step.rs).

pub trait Bus {
    fn read(&mut self, addr: u32) -> u8;
    fn write(&mut self, addr: u32, v: u8);
    /// An internal cycle.
    fn idle(&mut self);
}

pub const C: u8 = 0x01;
pub const Z: u8 = 0x02;
pub const I: u8 = 0x04;
pub const D: u8 = 0x08;
/// Index registers are 8 bits wide (break flag on the emulation-mode stack).
pub const X: u8 = 0x10;
/// The accumulator and memory accesses are 8 bits wide.
pub const M: u8 = 0x20;
pub const V: u8 = 0x40;
pub const N: u8 = 0x80;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cpu {
    pub a: u16,
    pub x: u16,
    pub y: u16,
    pub s: u16,
    pub d: u16,
    pub pc: u16,
    pub pb: u8,
    pub db: u8,
    pub p: u8,
    pub e: bool,
    pub waiting: bool,
    pub stopped: bool,
}

/// An effective address, and how the address of its second byte follows.
#[derive(Clone, Copy)]
enum Ea {
    /// Anywhere in the 24-bit space; carries into the next bank.
    Long(u32),
    /// Bank 0; wraps at 64 KiB.
    Zero(u16),
    /// Emulation mode with a page-aligned direct page: wraps in the page.
    Page(u16),
}

impl Ea {
    fn at(self, n: u16) -> u32 {
        match self {
            Ea::Long(a) => (a + n as u32) & 0xff_ffff,
            Ea::Zero(a) => a.wrapping_add(n) as u32,
            Ea::Page(a) => ((a & 0xff00) | (a.wrapping_add(n) & 0xff)) as u32,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Acc {
    Read,
    /// Stores and read-modify-writes always spend the indexing cycle.
    Write,
}

#[derive(Clone, Copy)]
enum Alu {
    Ora,
    And,
    Eor,
    Adc,
    Lda,
    Cmp,
    Sbc,
}

#[derive(Clone, Copy)]
enum Rmw {
    Asl,
    Rol,
    Lsr,
    Ror,
    Inc,
    Dec,
    Tsb,
    Trb,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Interrupt {
    Nmi,
    Irq,
}

impl Cpu {
    pub fn reset(&mut self, b: &mut impl Bus) {
        *self = Cpu { s: 0x01ff, p: M | X | I, e: true, ..Cpu::default() };
        self.pc = b.read(0xfffc) as u16 | (b.read(0xfffd) as u16) << 8;
    }

    pub fn pc24(&self) -> u32 {
        (self.pb as u32) << 16 | self.pc as u32
    }
    fn m8(&self) -> bool {
        self.p & M != 0
    }
    fn x8(&self) -> bool {
        self.p & X != 0
    }
    fn flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f
        } else {
            self.p &= !f
        }
    }
    fn nz(&mut self, v: u16, narrow: bool) {
        self.flag(Z, if narrow { v as u8 == 0 } else { v == 0 });
        self.flag(N, v & if narrow { 0x80 } else { 0x8000 } != 0);
    }
    /// Restores the invariants that the mode flags impose on the registers.
    fn normalize(&mut self) {
        if self.e {
            self.p |= M | X;
            self.s = 0x100 | (self.s & 0xff);
        }
        if self.x8() {
            self.x &= 0xff;
            self.y &= 0xff;
        }
    }

    fn fetch(&mut self, b: &mut impl Bus) -> u8 {
        let v = b.read(self.pc24());
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn fetch16(&mut self, b: &mut impl Bus) -> u16 {
        let l = self.fetch(b);
        l as u16 | (self.fetch(b) as u16) << 8
    }
    fn fetch24(&mut self, b: &mut impl Bus) -> u32 {
        let l = self.fetch16(b);
        l as u32 | (self.fetch(b) as u32) << 16
    }
    fn imm(&mut self, b: &mut impl Bus, narrow: bool) -> u16 {
        if narrow {
            self.fetch(b) as u16
        } else {
            self.fetch16(b)
        }
    }
    fn read16(&mut self, b: &mut impl Bus, ea: Ea) -> u16 {
        let l = b.read(ea.at(0));
        l as u16 | (b.read(ea.at(1)) as u16) << 8
    }
    fn load(&mut self, b: &mut impl Bus, ea: Ea, narrow: bool) -> u16 {
        if narrow {
            b.read(ea.at(0)) as u16
        } else {
            self.read16(b, ea)
        }
    }
    fn store(&mut self, b: &mut impl Bus, ea: Ea, v: u16, narrow: bool) {
        b.write(ea.at(0), v as u8);
        if !narrow {
            b.write(ea.at(1), (v >> 8) as u8);
        }
    }

    /// Pushes with the emulation-mode stack kept in page 1.
    fn push8(&mut self, b: &mut impl Bus, v: u8) {
        b.write(self.s as u32, v);
        self.s = self.s.wrapping_sub(1);
        if self.e {
            self.s = 0x100 | (self.s & 0xff);
        }
    }
    fn pull8(&mut self, b: &mut impl Bus) -> u8 {
        self.s = self.s.wrapping_add(1);
        if self.e {
            self.s = 0x100 | (self.s & 0xff);
        }
        b.read(self.s as u32)
    }
    fn push16(&mut self, b: &mut impl Bus, v: u16) {
        self.push8(b, (v >> 8) as u8);
        self.push8(b, v as u8);
    }
    fn pull16(&mut self, b: &mut impl Bus) -> u16 {
        let l = self.pull8(b);
        l as u16 | (self.pull8(b) as u16) << 8
    }
    // The instructions new to the 65816 use the full 16-bit stack pointer
    // while they run, even in emulation mode; it is put back in page 1 after.
    fn push8n(&mut self, b: &mut impl Bus, v: u8) {
        b.write(self.s as u32, v);
        self.s = self.s.wrapping_sub(1);
    }
    fn pull8n(&mut self, b: &mut impl Bus) -> u8 {
        self.s = self.s.wrapping_add(1);
        b.read(self.s as u32)
    }
    fn push16n(&mut self, b: &mut impl Bus, v: u16) {
        self.push8n(b, (v >> 8) as u8);
        self.push8n(b, v as u8);
    }
    fn pull16n(&mut self, b: &mut impl Bus) -> u16 {
        let l = self.pull8n(b);
        l as u16 | (self.pull8n(b) as u16) << 8
    }

    // ---- addressing modes ----

    fn dp_off(&mut self, b: &mut impl Bus) -> u16 {
        let o = self.fetch(b) as u16;
        if self.d & 0xff != 0 {
            b.idle();
        }
        o
    }
    fn dp(&mut self, b: &mut impl Bus) -> Ea {
        let o = self.dp_off(b);
        self.dp_ea(o)
    }
    fn dp_ea(&self, o: u16) -> Ea {
        if self.e && self.d & 0xff == 0 {
            Ea::Page(self.d | (o & 0xff))
        } else {
            Ea::Zero(self.d.wrapping_add(o))
        }
    }
    fn dp_idx(&mut self, b: &mut impl Bus, i: u16) -> Ea {
        let o = self.dp_off(b);
        b.idle();
        self.dp_ea(o.wrapping_add(i))
    }
    fn dbr(&self, a: u16) -> u32 {
        (self.db as u32) << 16 | a as u32
    }
    fn abs(&mut self, b: &mut impl Bus) -> Ea {
        let a = self.fetch16(b);
        Ea::Long(self.dbr(a))
    }
    fn indexed(&mut self, b: &mut impl Bus, base: u32, i: u16, acc: Acc) -> Ea {
        let a = (base + i as u32) & 0xff_ffff;
        if acc == Acc::Write || !self.x8() || (a ^ base) & 0xff00 != 0 {
            b.idle();
        }
        Ea::Long(a)
    }
    fn abs_idx(&mut self, b: &mut impl Bus, i: u16, acc: Acc) -> Ea {
        let a = self.fetch16(b);
        let base = self.dbr(a);
        self.indexed(b, base, i, acc)
    }
    fn long(&mut self, b: &mut impl Bus, i: u16) -> Ea {
        let a = self.fetch24(b);
        Ea::Long((a + i as u32) & 0xff_ffff)
    }
    fn ind(&mut self, b: &mut impl Bus) -> Ea {
        let p = self.dp(b);
        let a = self.read16(b, p);
        Ea::Long(self.dbr(a))
    }
    fn ind_x(&mut self, b: &mut impl Bus) -> Ea {
        let p = self.dp_idx(b, self.x);
        let a = self.read16(b, p);
        Ea::Long(self.dbr(a))
    }
    fn ind_y(&mut self, b: &mut impl Bus, acc: Acc) -> Ea {
        let p = self.dp(b);
        let a = self.read16(b, p);
        let base = self.dbr(a);
        self.indexed(b, base, self.y, acc)
    }
    fn ind_long(&mut self, b: &mut impl Bus, i: u16) -> Ea {
        let o = self.dp_off(b);
        let p = Ea::Zero(self.d.wrapping_add(o));
        let lo = self.read16(b, p) as u32;
        let hi = b.read(p.at(2)) as u32;
        Ea::Long(((hi << 16 | lo) + i as u32) & 0xff_ffff)
    }
    fn sr(&mut self, b: &mut impl Bus) -> Ea {
        let o = self.fetch(b) as u16;
        b.idle();
        Ea::Zero(self.s.wrapping_add(o))
    }
    fn sr_ind_y(&mut self, b: &mut impl Bus) -> Ea {
        let p = self.sr(b);
        let a = self.read16(b, p);
        b.idle();
        Ea::Long((self.dbr(a) + self.y as u32) & 0xff_ffff)
    }
    /// The operand of the regular column group (ORA AND EOR ADC STA LDA CMP
    /// SBC), chosen by the low five bits of the opcode.
    fn group(&mut self, b: &mut impl Bus, op: u8, acc: Acc) -> Ea {
        match op & 0x1f {
            0x01 => self.ind_x(b),
            0x03 => self.sr(b),
            0x05 => self.dp(b),
            0x07 => self.ind_long(b, 0),
            0x0d => self.abs(b),
            0x0f => self.long(b, 0),
            0x11 => self.ind_y(b, acc),
            0x12 => self.ind(b),
            0x13 => self.sr_ind_y(b),
            0x15 => self.dp_idx(b, self.x),
            0x17 => self.ind_long(b, self.y),
            0x19 => self.abs_idx(b, self.y, acc),
            0x1d => self.abs_idx(b, self.x, acc),
            0x1f => self.long(b, self.x),
            _ => unreachable!("not a group opcode: {op:02x}"),
        }
    }

    // ---- operations ----

    fn set_a(&mut self, v: u16) {
        if self.m8() {
            self.a = (self.a & 0xff00) | (v & 0xff);
        } else {
            self.a = v;
        }
        self.nz(v, self.m8());
    }
    /// ADC, and SBC with `v` complemented; decimal mode corrects per digit.
    fn add(&mut self, v: u16, sub: bool) {
        let (digits, mask, top) = if self.m8() { (2, 0xffu32, 0x80u32) } else { (4, 0xffff, 0x8000) };
        let a = self.a as u32 & mask;
        let v = (if sub { !v } else { v }) as u32 & mask;
        let mut carry = (self.p & C) as u32;
        let r = if self.p & D == 0 {
            let r = a + v + carry;
            self.flag(V, !(a ^ v) & (a ^ r) & top != 0);
            carry = (r > mask) as u32;
            r
        } else {
            let mut r = 0u32;
            for i in 0..digits {
                let sh = 4 * i;
                let mut d = (a >> sh & 0xf) + (v >> sh & 0xf) + carry;
                if i == digits - 1 {
                    // V comes from the sum before the last digit's correction.
                    let full = r | d << sh;
                    self.flag(V, !(a ^ v) & (a ^ full) & top != 0);
                }
                if sub {
                    if d <= 0xf {
                        d = d.wrapping_sub(6);
                        carry = 0;
                    } else {
                        carry = 1;
                    }
                } else {
                    if d > 9 {
                        d += 6;
                    }
                    carry = (d > 0xf) as u32;
                }
                r |= (d & 0xf) << sh;
            }
            r
        };
        self.flag(C, carry != 0);
        self.set_a((r & mask) as u16);
    }
    fn compare(&mut self, r: u16, v: u16, narrow: bool) {
        let mask = if narrow { 0xff } else { 0xffff };
        let (r, v) = (r & mask, v & mask);
        self.flag(C, r >= v);
        self.nz(r.wrapping_sub(v), narrow);
    }
    fn alu(&mut self, op: Alu, v: u16) {
        match op {
            Alu::Ora => self.set_a(self.a | v),
            Alu::And => self.set_a(self.a & v),
            Alu::Eor => self.set_a(self.a ^ v),
            Alu::Lda => self.set_a(v),
            Alu::Adc => self.add(v, false),
            Alu::Sbc => self.add(v, true),
            Alu::Cmp => self.compare(self.a, v, self.m8()),
        }
    }
    fn modify(&mut self, op: Rmw, v: u16) -> u16 {
        let narrow = self.m8();
        let (mask, top) = if narrow { (0xffu16, 0x80u16) } else { (0xffff, 0x8000) };
        let c = (self.p & C) as u16;
        let r = match op {
            Rmw::Asl | Rmw::Rol => {
                self.flag(C, v & top != 0);
                v << 1 | if matches!(op, Rmw::Rol) { c } else { 0 }
            }
            Rmw::Lsr | Rmw::Ror => {
                self.flag(C, v & 1 != 0);
                (v & mask) >> 1 | if matches!(op, Rmw::Ror) && c != 0 { top } else { 0 }
            }
            Rmw::Inc => v.wrapping_add(1),
            Rmw::Dec => v.wrapping_sub(1),
            Rmw::Tsb | Rmw::Trb => {
                self.flag(Z, v & self.a & mask == 0);
                return if matches!(op, Rmw::Tsb) { v | self.a } else { v & !self.a } & mask;
            }
        } & mask;
        self.nz(r, narrow);
        r
    }
    fn rmw(&mut self, b: &mut impl Bus, op: Rmw, ea: Ea) {
        let narrow = self.m8();
        let v = self.load(b, ea, narrow);
        b.idle();
        let r = self.modify(op, v);
        // The high byte is written first.
        if !narrow {
            b.write(ea.at(1), (r >> 8) as u8);
        }
        b.write(ea.at(0), r as u8);
    }
    fn rmw_a(&mut self, b: &mut impl Bus, op: Rmw) {
        b.idle();
        let r = self.modify(op, self.a);
        self.a = if self.m8() { (self.a & 0xff00) | r } else { r };
    }
    fn bit(&mut self, v: u16) {
        let narrow = self.m8();
        let (n, o) = if narrow { (0x80, 0x40) } else { (0x8000, 0x4000) };
        self.flag(N, v & n != 0);
        self.flag(V, v & o != 0);
        self.flag(Z, v & self.a & if narrow { 0xff } else { 0xffff } == 0);
    }
    fn set_x(&mut self, v: u16) {
        self.x = if self.x8() { v & 0xff } else { v };
        self.nz(v, self.x8());
    }
    fn set_y(&mut self, v: u16) {
        self.y = if self.x8() { v & 0xff } else { v };
        self.nz(v, self.x8());
    }
    fn branch(&mut self, b: &mut impl Bus, taken: bool) {
        let o = self.fetch(b) as i8;
        if taken {
            let to = self.pc.wrapping_add(o as u16);
            b.idle();
            if self.e && (to ^ self.pc) & 0xff00 != 0 {
                b.idle();
            }
            self.pc = to;
        }
    }
    fn block_move(&mut self, b: &mut impl Bus, step: u16) {
        let dst = self.fetch(b);
        let src = self.fetch(b);
        self.db = dst;
        let v = b.read((src as u32) << 16 | self.x as u32);
        b.write((dst as u32) << 16 | self.y as u32, v);
        b.idle();
        b.idle();
        self.x = self.x.wrapping_add(step);
        self.y = self.y.wrapping_add(step);
        self.normalize();
        self.a = self.a.wrapping_sub(1);
        if self.a != 0xffff {
            self.pc = self.pc.wrapping_sub(3);
        }
    }
    fn vector(&mut self, b: &mut impl Bus, native: u16, emulation: u16, p: u8) {
        if !self.e {
            self.push8(b, self.pb);
        }
        self.push16(b, self.pc);
        self.push8(b, p);
        self.p = (self.p | I) & !D;
        self.pb = 0;
        let v = if self.e { emulation } else { native };
        self.pc = self.read16(b, Ea::Zero(v));
    }

    /// Takes an interrupt (the caller checks the I flag for IRQ).
    pub fn interrupt(&mut self, b: &mut impl Bus, kind: Interrupt) {
        self.waiting = false;
        b.read(self.pc24());
        b.idle();
        let (n, e) = match kind {
            Interrupt::Nmi => (0xffea, 0xfffa),
            Interrupt::Irq => (0xffee, 0xfffe),
        };
        let p = if self.e { self.p & !X } else { self.p };
        self.vector(b, n, e, p);
    }

    /// Runs one instruction (one byte of a block move).
    pub fn step(&mut self, b: &mut impl Bus) {
        if self.stopped || self.waiting {
            b.idle();
            return;
        }
        let op = self.fetch(b);
        match op {
            // ORA AND EOR ADC STA LDA CMP SBC
            _ if op & 0x03 == 0x01 || op & 0x1f == 0x12 || op & 0x03 == 0x03 && op & 0x0f != 0x0b => {
                if op & 0x1f == 0x09 {
                    if op == 0x89 {
                        // BIT # changes only Z.
                        let v = self.imm(b, self.m8());
                        let mask = if self.m8() { 0xff } else { 0xffff };
                        self.flag(Z, v & self.a & mask == 0);
                        return;
                    }
                    let v = self.imm(b, self.m8());
                    self.alu(alu_of(op), v);
                } else if op >> 5 == 4 {
                    let ea = self.group(b, op, Acc::Write);
                    self.store(b, ea, self.a, self.m8());
                } else {
                    let ea = self.group(b, op, Acc::Read);
                    let v = self.load(b, ea, self.m8());
                    self.alu(alu_of(op), v);
                }
            }

            // Shifts, INC, DEC, TSB, TRB
            0x06 | 0x26 | 0x46 | 0x66 | 0xe6 | 0xc6 => {
                let ea = self.dp(b);
                self.rmw(b, rmw_of(op), ea);
            }
            0x0e | 0x2e | 0x4e | 0x6e | 0xee | 0xce => {
                let ea = self.abs(b);
                self.rmw(b, rmw_of(op), ea);
            }
            0x16 | 0x36 | 0x56 | 0x76 | 0xf6 | 0xd6 => {
                let ea = self.dp_idx(b, self.x);
                self.rmw(b, rmw_of(op), ea);
            }
            0x1e | 0x3e | 0x5e | 0x7e | 0xfe | 0xde => {
                let ea = self.abs_idx(b, self.x, Acc::Write);
                self.rmw(b, rmw_of(op), ea);
            }
            0x0a => self.rmw_a(b, Rmw::Asl),
            0x2a => self.rmw_a(b, Rmw::Rol),
            0x4a => self.rmw_a(b, Rmw::Lsr),
            0x6a => self.rmw_a(b, Rmw::Ror),
            0x1a => self.rmw_a(b, Rmw::Inc),
            0x3a => self.rmw_a(b, Rmw::Dec),
            0x04 => {
                let ea = self.dp(b);
                self.rmw(b, Rmw::Tsb, ea)
            }
            0x0c => {
                let ea = self.abs(b);
                self.rmw(b, Rmw::Tsb, ea)
            }
            0x14 => {
                let ea = self.dp(b);
                self.rmw(b, Rmw::Trb, ea)
            }
            0x1c => {
                let ea = self.abs(b);
                self.rmw(b, Rmw::Trb, ea)
            }

            // BIT
            0x24 | 0x2c | 0x34 | 0x3c => {
                let ea = match op {
                    0x24 => self.dp(b),
                    0x2c => self.abs(b),
                    0x34 => self.dp_idx(b, self.x),
                    _ => self.abs_idx(b, self.x, Acc::Read),
                };
                let v = self.load(b, ea, self.m8());
                self.bit(v);
            }

            // STZ, STX, STY
            0x64 | 0x9c | 0x74 | 0x9e => {
                let ea = match op {
                    0x64 => self.dp(b),
                    0x9c => self.abs(b),
                    0x74 => self.dp_idx(b, self.x),
                    _ => self.abs_idx(b, self.x, Acc::Write),
                };
                self.store(b, ea, 0, self.m8());
            }
            0x86 | 0x8e | 0x96 => {
                let ea = match op {
                    0x86 => self.dp(b),
                    0x8e => self.abs(b),
                    _ => self.dp_idx(b, self.y),
                };
                self.store(b, ea, self.x, self.x8());
            }
            0x84 | 0x8c | 0x94 => {
                let ea = match op {
                    0x84 => self.dp(b),
                    0x8c => self.abs(b),
                    _ => self.dp_idx(b, self.x),
                };
                self.store(b, ea, self.y, self.x8());
            }

            // LDX, LDY, CPX, CPY
            0xa2 | 0xa6 | 0xae | 0xb6 | 0xbe => {
                let v = if op == 0xa2 {
                    self.imm(b, self.x8())
                } else {
                    let ea = match op {
                        0xa6 => self.dp(b),
                        0xae => self.abs(b),
                        0xb6 => self.dp_idx(b, self.y),
                        _ => self.abs_idx(b, self.y, Acc::Read),
                    };
                    self.load(b, ea, self.x8())
                };
                self.set_x(v);
            }
            0xa0 | 0xa4 | 0xac | 0xb4 | 0xbc => {
                let v = if op == 0xa0 {
                    self.imm(b, self.x8())
                } else {
                    let ea = match op {
                        0xa4 => self.dp(b),
                        0xac => self.abs(b),
                        0xb4 => self.dp_idx(b, self.x),
                        _ => self.abs_idx(b, self.x, Acc::Read),
                    };
                    self.load(b, ea, self.x8())
                };
                self.set_y(v);
            }
            0xe0 | 0xe4 | 0xec | 0xc0 | 0xc4 | 0xcc => {
                let narrow = self.x8();
                let v = match op & 0x0f {
                    0x00 => self.imm(b, narrow),
                    0x04 => {
                        let ea = self.dp(b);
                        self.load(b, ea, narrow)
                    }
                    _ => {
                        let ea = self.abs(b);
                        self.load(b, ea, narrow)
                    }
                };
                let r = if op >= 0xe0 { self.x } else { self.y };
                self.compare(r, v, narrow);
            }

            // Register increments and transfers
            0xe8 | 0xca | 0xc8 | 0x88 => {
                b.idle();
                match op {
                    0xe8 => self.set_x(self.x.wrapping_add(1)),
                    0xca => self.set_x(self.x.wrapping_sub(1)),
                    0xc8 => self.set_y(self.y.wrapping_add(1)),
                    _ => self.set_y(self.y.wrapping_sub(1)),
                }
            }
            0xaa | 0xa8 | 0x8a | 0x98 | 0x9b | 0xbb | 0xba | 0x9a | 0x5b | 0x7b | 0x1b | 0x3b => {
                b.idle();
                match op {
                    0xaa => self.set_x(self.a),
                    0xa8 => self.set_y(self.a),
                    0x8a => self.set_a(self.x),
                    0x98 => self.set_a(self.y),
                    0x9b => self.set_y(self.x),
                    0xbb => self.set_x(self.y),
                    0xba => self.set_x(self.s),
                    0x9a => {
                        self.s = self.x;
                        self.normalize();
                    }
                    0x5b => {
                        self.d = self.a;
                        self.nz(self.d, false);
                    }
                    0x7b => {
                        self.a = self.d;
                        self.nz(self.a, false);
                    }
                    0x1b => {
                        self.s = self.a;
                        self.normalize();
                    }
                    _ => {
                        self.a = self.s;
                        self.nz(self.a, false);
                    }
                }
            }
            0xeb => {
                b.idle();
                b.idle();
                self.a = self.a.rotate_left(8);
                self.nz(self.a, true);
            }

            // Flags
            0x18 | 0x38 | 0x58 | 0x78 | 0xb8 | 0xd8 | 0xf8 => {
                b.idle();
                match op {
                    0x18 => self.flag(C, false),
                    0x38 => self.flag(C, true),
                    0x58 => self.flag(I, false),
                    0x78 => self.flag(I, true),
                    0xb8 => self.flag(V, false),
                    0xd8 => self.flag(D, false),
                    _ => self.flag(D, true),
                }
            }
            0xc2 | 0xe2 => {
                let v = self.fetch(b);
                b.idle();
                if op == 0xc2 {
                    self.p &= !v
                } else {
                    self.p |= v
                }
                self.normalize();
            }
            0xfb => {
                b.idle();
                let c = self.p & C != 0;
                self.flag(C, self.e);
                self.e = c;
                self.normalize();
            }

            // Stack
            0x48 | 0xda | 0x5a => {
                b.idle();
                let (v, narrow) = match op {
                    0x48 => (self.a, self.m8()),
                    0xda => (self.x, self.x8()),
                    _ => (self.y, self.x8()),
                };
                if narrow {
                    self.push8(b, v as u8);
                } else {
                    self.push16(b, v);
                }
            }
            0x68 | 0xfa | 0x7a => {
                b.idle();
                b.idle();
                let narrow = if op == 0x68 { self.m8() } else { self.x8() };
                let v = if narrow { self.pull8(b) as u16 } else { self.pull16(b) };
                match op {
                    0x68 => self.set_a(v),
                    0xfa => self.set_x(v),
                    _ => self.set_y(v),
                }
            }
            0x08 => {
                b.idle();
                self.push8(b, self.p);
            }
            0x28 => {
                b.idle();
                b.idle();
                self.p = self.pull8(b);
                self.normalize();
            }
            0x8b | 0x4b => {
                b.idle();
                let v = if op == 0x8b { self.db } else { self.pb };
                self.push8(b, v);
            }
            0xab => {
                b.idle();
                b.idle();
                self.db = self.pull8n(b);
                self.normalize();
                self.nz(self.db as u16, true);
            }
            0x0b => {
                b.idle();
                self.push16n(b, self.d);
                self.normalize();
            }
            0x2b => {
                b.idle();
                b.idle();
                self.d = self.pull16n(b);
                self.normalize();
                self.nz(self.d, false);
            }
            0xf4 => {
                let v = self.fetch16(b);
                self.push16n(b, v);
                self.normalize();
            }
            0xd4 => {
                let o = self.dp_off(b);
                let v = self.read16(b, Ea::Zero(self.d.wrapping_add(o)));
                self.push16n(b, v);
                self.normalize();
            }
            0x62 => {
                let o = self.fetch16(b);
                b.idle();
                self.push16n(b, self.pc.wrapping_add(o));
                self.normalize();
            }

            // Branches and jumps
            0x10 => self.branch(b, self.p & N == 0),
            0x30 => self.branch(b, self.p & N != 0),
            0x50 => self.branch(b, self.p & V == 0),
            0x70 => self.branch(b, self.p & V != 0),
            0x90 => self.branch(b, self.p & C == 0),
            0xb0 => self.branch(b, self.p & C != 0),
            0xd0 => self.branch(b, self.p & Z == 0),
            0xf0 => self.branch(b, self.p & Z != 0),
            0x80 => self.branch(b, true),
            0x82 => {
                let o = self.fetch16(b);
                b.idle();
                self.pc = self.pc.wrapping_add(o);
            }
            0x4c => self.pc = self.fetch16(b),
            0x5c => {
                let a = self.fetch24(b);
                self.pc = a as u16;
                self.pb = (a >> 16) as u8;
            }
            0x6c => {
                let p = self.fetch16(b);
                self.pc = self.read16(b, Ea::Zero(p));
            }
            0xdc => {
                let p = Ea::Zero(self.fetch16(b));
                self.pc = self.read16(b, p);
                self.pb = b.read(p.at(2));
            }
            0x7c => {
                let p = self.fetch16(b);
                b.idle();
                self.pc = self.read_pb16(b, p.wrapping_add(self.x));
            }
            0x20 => {
                let a = self.fetch16(b);
                b.idle();
                self.push16(b, self.pc.wrapping_sub(1));
                self.pc = a;
            }
            0x22 => {
                let a = self.fetch16(b);
                self.push8n(b, self.pb);
                b.idle();
                let bank = self.fetch(b);
                self.push16n(b, self.pc.wrapping_sub(1));
                self.normalize();
                self.pc = a;
                self.pb = bank;
            }
            0xfc => {
                let lo = self.fetch(b) as u16;
                self.push16n(b, self.pc);
                let p = lo | (self.fetch(b) as u16) << 8;
                b.idle();
                self.pc = self.read_pb16(b, p.wrapping_add(self.x));
                self.normalize();
            }
            0x60 => {
                b.idle();
                b.idle();
                self.pc = self.pull16(b).wrapping_add(1);
                b.idle();
            }
            0x6b => {
                b.idle();
                b.idle();
                self.pc = self.pull16n(b).wrapping_add(1);
                self.pb = self.pull8n(b);
                self.normalize();
            }
            0x40 => {
                b.idle();
                b.idle();
                self.p = self.pull8(b);
                self.pc = self.pull16(b);
                if !self.e {
                    self.pb = self.pull8(b);
                }
                self.normalize();
            }
            0x00 | 0x02 => {
                self.fetch(b);
                let (n, e) = if op == 0 { (0xffe6, 0xfffe) } else { (0xffe4, 0xfff4) };
                self.vector(b, n, e, self.p);
            }

            0x44 => self.block_move(b, 0xffff),
            0x54 => self.block_move(b, 1),
            0xea => b.idle(),
            0x42 => {
                self.fetch(b);
            }
            0xcb => {
                b.idle();
                b.idle();
                self.waiting = true;
            }
            0xdb => {
                b.idle();
                b.idle();
                self.stopped = true;
            }
            _ => unreachable!("opcode {op:02x}"),
        }
    }

    fn read_pb16(&mut self, b: &mut impl Bus, a: u16) -> u16 {
        let bank = (self.pb as u32) << 16;
        let l = b.read(bank | a as u32);
        l as u16 | (b.read(bank | a.wrapping_add(1) as u32) as u16) << 8
    }
}

fn alu_of(op: u8) -> Alu {
    match op >> 5 {
        0 => Alu::Ora,
        1 => Alu::And,
        2 => Alu::Eor,
        3 => Alu::Adc,
        5 => Alu::Lda,
        6 => Alu::Cmp,
        _ => Alu::Sbc,
    }
}

fn rmw_of(op: u8) -> Rmw {
    match op >> 5 {
        0 => Rmw::Asl,
        1 => Rmw::Rol,
        2 => Rmw::Lsr,
        3 => Rmw::Ror,
        6 => Rmw::Dec,
        _ => Rmw::Inc,
    }
}
