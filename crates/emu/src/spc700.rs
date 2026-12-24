//! The sound CPU. One instruction at a time; cycle counts from a table.

pub trait SpcBus {
    fn read(&mut self, a: u16) -> u8;
    fn write(&mut self, a: u16, v: u8);
}

const C: u8 = 0x01;
const Z: u8 = 0x02;
const I: u8 = 0x04;
const H: u8 = 0x08;
const B: u8 = 0x10;
const P: u8 = 0x20;
const V: u8 = 0x40;
const N: u8 = 0x80;

#[rustfmt::skip]
const CYCLES: [u8; 256] = [
    2,8,4,5,3,4,3,6,2,6,5,4,5,4,6,8, 2,8,4,5,4,5,5,6,5,5,6,5,2,2,4,6,
    2,8,4,5,3,4,3,6,2,6,5,4,5,4,5,2, 2,8,4,5,4,5,5,6,5,5,6,5,2,2,3,8,
    2,8,4,5,3,4,3,6,2,6,4,4,5,4,6,6, 2,8,4,5,4,5,5,6,5,5,4,5,2,2,4,3,
    2,8,4,5,3,4,3,6,2,6,4,4,5,4,5,5, 2,8,4,5,4,5,5,6,5,5,5,5,2,2,3,6,
    2,8,4,5,3,4,3,6,2,6,5,4,5,2,4,5, 2,8,4,5,4,5,5,6,5,5,5,5,2,2,12,5,
    3,8,4,5,3,4,3,6,2,6,4,4,5,2,4,4, 2,8,4,5,4,5,5,6,5,5,5,5,2,2,3,4,
    3,8,4,5,4,5,4,7,2,5,6,4,5,2,4,9, 2,8,4,5,5,6,6,7,4,5,5,5,2,2,6,3,
    2,8,4,5,3,4,3,6,2,4,5,3,4,3,4,3, 2,8,4,5,4,5,5,6,3,4,5,4,2,2,4,3,
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spc700 {
    pub a: u8,
    pub x: u8,
    pub y: u8,
    pub sp: u8,
    pub pc: u16,
    pub p: u8,
    pub stopped: bool,
}

impl Spc700 {
    fn flag(&mut self, f: u8, on: bool) {
        if on {
            self.p |= f
        } else {
            self.p &= !f
        }
    }
    fn nz(&mut self, v: u8) -> u8 {
        self.flag(Z, v == 0);
        self.flag(N, v & 0x80 != 0);
        v
    }
    fn nz16(&mut self, v: u16) {
        self.flag(Z, v == 0);
        self.flag(N, v & 0x8000 != 0);
    }
    fn ya(&self) -> u16 {
        (self.y as u16) << 8 | self.a as u16
    }
    fn set_ya(&mut self, v: u16) {
        self.a = v as u8;
        self.y = (v >> 8) as u8;
    }
    fn fetch(&mut self, b: &mut impl SpcBus) -> u8 {
        let v = b.read(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }
    fn fetch16(&mut self, b: &mut impl SpcBus) -> u16 {
        let l = self.fetch(b);
        l as u16 | (self.fetch(b) as u16) << 8
    }
    fn page(&self) -> u16 {
        if self.p & P != 0 {
            0x100
        } else {
            0
        }
    }
    fn dp(&mut self, b: &mut impl SpcBus, i: u8) -> u16 {
        self.page() | self.fetch(b).wrapping_add(i) as u16
    }
    fn next(a: u16) -> u16 {
        a & 0xff00 | (a as u8).wrapping_add(1) as u16
    }
    fn word(&mut self, b: &mut impl SpcBus, a: u16) -> u16 {
        let l = b.read(a);
        l as u16 | (b.read(Self::next(a)) as u16) << 8
    }
    fn push(&mut self, b: &mut impl SpcBus, v: u8) {
        b.write(0x100 | self.sp as u16, v);
        self.sp = self.sp.wrapping_sub(1);
    }
    fn pop(&mut self, b: &mut impl SpcBus) -> u8 {
        self.sp = self.sp.wrapping_add(1);
        b.read(0x100 | self.sp as u16)
    }
    fn push16(&mut self, b: &mut impl SpcBus, v: u16) {
        self.push(b, (v >> 8) as u8);
        self.push(b, v as u8);
    }
    fn pop16(&mut self, b: &mut impl SpcBus) -> u16 {
        let l = self.pop(b);
        l as u16 | (self.pop(b) as u16) << 8
    }
    fn branch(&mut self, b: &mut impl SpcBus, on: bool) -> u32 {
        let o = self.fetch(b) as i8;
        if on {
            self.pc = self.pc.wrapping_add(o as u16);
            2
        } else {
            0
        }
    }
    fn adc(&mut self, x: u8, y: u8) -> u8 {
        let r = x as u16 + y as u16 + (self.p & C) as u16;
        self.flag(C, r > 0xff);
        self.flag(H, (x ^ y ^ r as u8) & 0x10 != 0);
        self.flag(V, !(x ^ y) & (x ^ r as u8) & 0x80 != 0);
        self.nz(r as u8)
    }
    fn cmp(&mut self, x: u8, y: u8) {
        self.flag(C, x >= y);
        self.nz(x.wrapping_sub(y));
    }
    /// OR AND EOR CMP ADC SBC, by the opcode's top three bits.
    fn alu(&mut self, op: u8, x: u8, y: u8) -> u8 {
        match op >> 5 {
            0 => self.nz(x | y),
            1 => self.nz(x & y),
            2 => self.nz(x ^ y),
            3 => {
                self.cmp(x, y);
                x
            }
            4 => self.adc(x, y),
            _ => self.adc(x, !y),
        }
    }
    /// ASL ROL LSR ROR DEC INC, by the opcode's top three bits.
    fn shift(&mut self, op: u8, v: u8) -> u8 {
        let c = self.p & C;
        let r = match op >> 5 {
            0 | 1 => {
                self.flag(C, v & 0x80 != 0);
                v << 1 | if op >> 5 == 1 { c } else { 0 }
            }
            2 | 3 => {
                self.flag(C, v & 1 != 0);
                v >> 1 | if op >> 5 == 3 { c << 7 } else { 0 }
            }
            4 => v.wrapping_sub(1),
            _ => v.wrapping_add(1),
        };
        self.nz(r)
    }
    /// The address of an accumulator operand in columns 4-7.
    fn operand(&mut self, b: &mut impl SpcBus, op: u8) -> u16 {
        match op & 0x1f {
            0x04 => self.dp(b, 0),
            0x14 => self.dp(b, self.x),
            0x05 => self.fetch16(b),
            0x15 => self.fetch16(b).wrapping_add(self.x as u16),
            0x06 => self.page() | self.x as u16,
            0x16 => self.fetch16(b).wrapping_add(self.y as u16),
            0x07 => {
                let p = self.dp(b, self.x);
                self.word(b, p)
            }
            _ => {
                let p = self.dp(b, 0);
                self.word(b, p).wrapping_add(self.y as u16)
            }
        }
    }

    /// Runs one instruction and returns its cycles.
    pub fn step(&mut self, b: &mut impl SpcBus) -> u32 {
        if self.stopped {
            return 2;
        }
        let op = self.fetch(b);
        let mut extra = 0;
        match op {
            _ if op & 0x0f == 1 => {
                self.push16(b, self.pc);
                let v = 0xffde - 2 * (op >> 4) as u16;
                self.pc = b.read(v) as u16 | (b.read(v + 1) as u16) << 8;
            }
            _ if op & 0x0f == 2 => {
                let a = self.dp(b, 0);
                let bit = 1 << (op >> 5);
                let v = b.read(a);
                b.write(a, if op & 0x10 == 0 { v | bit } else { v & !bit });
            }
            _ if op & 0x0f == 3 => {
                let a = self.dp(b, 0);
                let set = b.read(a) & 1 << (op >> 5) != 0;
                extra = self.branch(b, set == (op & 0x10 == 0));
            }
            _ if (4..8).contains(&(op & 0x0f)) => {
                let a = self.operand(b, op);
                match op >> 5 {
                    6 => {
                        b.read(a);
                        b.write(a, self.a)
                    }
                    7 => {
                        let v = b.read(a);
                        self.a = self.nz(v);
                    }
                    _ => {
                        let v = b.read(a);
                        self.a = self.alu(op, self.a, v);
                    }
                }
            }
            0x08 | 0x28 | 0x48 | 0x68 | 0x88 | 0xa8 => {
                let v = self.fetch(b);
                self.a = self.alu(op, self.a, v);
            }
            0x18 | 0x38 | 0x58 | 0x78 | 0x98 | 0xb8 | 0x09 | 0x29 | 0x49 | 0x69 | 0x89 | 0xa9 | 0x19 | 0x39 | 0x59 | 0x79 | 0x99 | 0xb9 => {
                let (v, a) = if op & 0x1f == 0x19 {
                    let v = b.read(self.page() | self.y as u16);
                    (v, self.page() | self.x as u16)
                } else if op & 0x0f == 8 {
                    let v = self.fetch(b);
                    (v, self.dp(b, 0))
                } else {
                    let s = self.dp(b, 0);
                    let v = b.read(s);
                    (v, self.dp(b, 0))
                };
                let x = b.read(a);
                let r = self.alu(op, x, v);
                if op >> 5 != 3 {
                    b.write(a, r);
                }
            }
            0xe8 => {
                let v = self.fetch(b);
                self.a = self.nz(v);
            }
            0xcd => {
                let v = self.fetch(b);
                self.x = self.nz(v);
            }
            0x8d => {
                let v = self.fetch(b);
                self.y = self.nz(v);
            }
            0xf8 | 0xf9 | 0xe9 => {
                let a = match op {
                    0xf8 => self.dp(b, 0),
                    0xf9 => self.dp(b, self.y),
                    _ => self.fetch16(b),
                };
                let v = b.read(a);
                self.x = self.nz(v);
            }
            0xeb | 0xfb | 0xec => {
                let a = match op {
                    0xeb => self.dp(b, 0),
                    0xfb => self.dp(b, self.x),
                    _ => self.fetch16(b),
                };
                let v = b.read(a);
                self.y = self.nz(v);
            }
            0xd8 | 0xd9 | 0xc9 | 0xcb | 0xdb | 0xcc => {
                let a = match op {
                    0xd8 | 0xcb => self.dp(b, 0),
                    0xd9 => self.dp(b, self.y),
                    0xdb => self.dp(b, self.x),
                    _ => self.fetch16(b),
                };
                b.read(a);
                b.write(a, if matches!(op, 0xd8 | 0xd9 | 0xc9) { self.x } else { self.y });
            }
            0x8f => {
                let v = self.fetch(b);
                let a = self.dp(b, 0);
                b.read(a);
                b.write(a, v);
            }
            0xfa => {
                let s = self.dp(b, 0);
                let v = b.read(s);
                let a = self.dp(b, 0);
                b.write(a, v);
            }
            0xaf => {
                b.write(self.page() | self.x as u16, self.a);
                self.x = self.x.wrapping_add(1);
            }
            0xbf => {
                let v = b.read(self.page() | self.x as u16);
                self.x = self.x.wrapping_add(1);
                self.a = self.nz(v);
            }
            0xc8 | 0xad => {
                let v = self.fetch(b);
                self.cmp(if op == 0xc8 { self.x } else { self.y }, v);
            }
            0x1e | 0x3e | 0x5e | 0x7e => {
                let a = if op & 0x20 == 0 { self.fetch16(b) } else { self.dp(b, 0) };
                let v = b.read(a);
                self.cmp(if op < 0x40 { self.x } else { self.y }, v);
            }
            // Shifts and counts on memory and registers
            0x0b | 0x2b | 0x4b | 0x6b | 0x8b | 0xab | 0x1b | 0x3b | 0x5b | 0x7b | 0x9b | 0xbb | 0x0c | 0x2c | 0x4c | 0x6c | 0x8c | 0xac => {
                let a = match op & 0x1f {
                    0x0b => self.dp(b, 0),
                    0x1b => self.dp(b, self.x),
                    _ => self.fetch16(b),
                };
                let v = b.read(a);
                let r = self.shift(op, v);
                b.write(a, r);
            }
            0x1c | 0x3c | 0x5c | 0x7c | 0x9c | 0xbc => self.a = self.shift(op, self.a),
            0xdc => self.y = self.nz(self.y.wrapping_sub(1)),
            0xfc => self.y = self.nz(self.y.wrapping_add(1)),
            0x1d => self.x = self.nz(self.x.wrapping_sub(1)),
            0x3d => self.x = self.nz(self.x.wrapping_add(1)),
            0x5d => self.x = self.nz(self.a),
            0x7d => self.a = self.nz(self.x),
            0x9d => self.x = self.nz(self.sp),
            0xbd => self.sp = self.x,
            0xdd => self.a = self.nz(self.y),
            0xfd => self.y = self.nz(self.a),
            0x9f => self.a = self.nz(self.a.rotate_left(4)),
            // Single-bit operations on a 13-bit address
            0x0a | 0x2a | 0x4a | 0x6a | 0x8a | 0xaa | 0xca | 0xea => {
                let w = self.fetch16(b);
                let (a, bit) = (w & 0x1fff, w >> 13);
                let v = b.read(a);
                let m = v >> bit & 1;
                let c = self.p & C;
                match op {
                    0x0a => self.flag(C, c | m != 0),
                    0x2a => self.flag(C, c | (m ^ 1) != 0),
                    0x4a => self.flag(C, c & m != 0),
                    0x6a => self.flag(C, c & (m ^ 1) != 0),
                    0x8a => self.flag(C, c ^ m != 0),
                    0xaa => self.flag(C, m != 0),
                    0xca => b.write(a, v & !(1 << bit) | c << bit),
                    _ => b.write(a, v ^ 1 << bit),
                }
            }
            // 16-bit operations
            0x1a | 0x3a => {
                let a = self.dp(b, 0);
                let v = self.word(b, a);
                let r = if op == 0x1a { v.wrapping_sub(1) } else { v.wrapping_add(1) };
                b.write(a, r as u8);
                b.write(Self::next(a), (r >> 8) as u8);
                self.nz16(r);
            }
            0x5a | 0x7a | 0x9a | 0xba => {
                let a = self.dp(b, 0);
                let v = self.word(b, a);
                let ya = self.ya();
                match op {
                    0x5a => {
                        self.flag(C, ya >= v);
                        self.nz16(ya.wrapping_sub(v));
                    }
                    0xba => {
                        self.set_ya(v);
                        self.nz16(v);
                    }
                    _ => {
                        let v = if op == 0x7a { v } else { !v };
                        self.flag(C, op == 0x9a);
                        let lo = self.adc(ya as u8, v as u8);
                        let hi = self.adc((ya >> 8) as u8, (v >> 8) as u8);
                        self.set_ya((hi as u16) << 8 | lo as u16);
                        self.nz16(self.ya());
                    }
                }
            }
            0xda => {
                let a = self.dp(b, 0);
                b.read(a);
                b.write(a, self.a);
                b.write(Self::next(a), self.y);
            }
            0xcf => {
                let r = self.y as u16 * self.a as u16;
                self.set_ya(r);
                self.nz(self.y);
            }
            0x9e => {
                let (ya, x) = (self.ya() as u32, self.x as u32);
                self.flag(H, self.y & 15 >= self.x & 15);
                self.flag(V, self.y >= self.x);
                if (self.y as u32) < x << 1 {
                    self.a = (ya / x) as u8;
                    self.y = (ya % x) as u8;
                } else {
                    self.a = (255 - (ya - (x << 9)) / (256 - x)) as u8;
                    self.y = (x + (ya - (x << 9)) % (256 - x)) as u8;
                }
                self.nz(self.a);
            }
            0xdf => {
                if self.p & C != 0 || self.a > 0x99 {
                    self.a = self.a.wrapping_add(0x60);
                    self.p |= C;
                }
                if self.p & H != 0 || self.a & 15 > 9 {
                    self.a = self.a.wrapping_add(6);
                }
                self.nz(self.a);
            }
            0xbe => {
                if self.p & C == 0 || self.a > 0x99 {
                    self.a = self.a.wrapping_sub(0x60);
                    self.p &= !C;
                }
                if self.p & H == 0 || self.a & 15 > 9 {
                    self.a = self.a.wrapping_sub(6);
                }
                self.nz(self.a);
            }
            0x0e | 0x4e => {
                let a = self.fetch16(b);
                let v = b.read(a);
                b.read(a);
                self.nz(self.a.wrapping_sub(v));
                b.write(a, if op == 0x0e { v | self.a } else { v & !self.a });
            }
            // Stack
            0x0d => self.push(b, self.p),
            0x2d => self.push(b, self.a),
            0x4d => self.push(b, self.x),
            0x6d => self.push(b, self.y),
            0x8e => self.p = self.pop(b),
            0xae => self.a = self.pop(b),
            0xce => self.x = self.pop(b),
            0xee => self.y = self.pop(b),
            // Control flow
            0x10 => extra = self.branch(b, self.p & N == 0),
            0x30 => extra = self.branch(b, self.p & N != 0),
            0x50 => extra = self.branch(b, self.p & V == 0),
            0x70 => extra = self.branch(b, self.p & V != 0),
            0x90 => extra = self.branch(b, self.p & C == 0),
            0xb0 => extra = self.branch(b, self.p & C != 0),
            0xd0 => extra = self.branch(b, self.p & Z == 0),
            0xf0 => extra = self.branch(b, self.p & Z != 0),
            0x2f => extra = self.branch(b, true),
            0x2e | 0xde => {
                let a = self.dp(b, if op == 0xde { self.x } else { 0 });
                let v = b.read(a);
                extra = self.branch(b, v != self.a);
            }
            0x6e => {
                let a = self.dp(b, 0);
                let v = b.read(a).wrapping_sub(1);
                b.write(a, v);
                extra = self.branch(b, v != 0);
            }
            0xfe => {
                self.y = self.y.wrapping_sub(1);
                extra = self.branch(b, self.y != 0);
            }
            0x5f => self.pc = self.fetch16(b),
            0x1f => {
                let a = self.fetch16(b).wrapping_add(self.x as u16);
                self.pc = b.read(a) as u16 | (b.read(a.wrapping_add(1)) as u16) << 8;
            }
            0x3f => {
                let a = self.fetch16(b);
                self.push16(b, self.pc);
                self.pc = a;
            }
            0x4f => {
                let a = self.fetch(b);
                self.push16(b, self.pc);
                self.pc = 0xff00 | a as u16;
            }
            0x6f => self.pc = self.pop16(b),
            0x7f => {
                self.p = self.pop(b);
                self.pc = self.pop16(b);
            }
            0x0f => {
                self.push16(b, self.pc);
                self.push(b, self.p);
                self.p = (self.p | B) & !I;
                self.pc = b.read(0xffde) as u16 | (b.read(0xffdf) as u16) << 8;
            }
            // Flags
            0x00 => {}
            0x20 => self.flag(P, false),
            0x40 => self.flag(P, true),
            0x60 => self.flag(C, false),
            0x80 => self.flag(C, true),
            0xed => self.p ^= C,
            0xe0 => self.p &= !(V | H),
            0xa0 => self.flag(I, true),
            0xc0 => self.flag(I, false),
            0xef | 0xff => self.stopped = true,
            _ => unreachable!("spc700 opcode {op:02x}"),
        }
        CYCLES[op as usize] as u32 + extra
    }
}
