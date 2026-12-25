//! The console around the CPU: memory map and access speeds, the CPU-side
//! registers, interrupts and the frame. Time is counted in master clocks
//! (21.477 MHz NTSC); every bus access and internal cycle advances it.

use crate::apu::Apu;
use crate::cart::{Cart, Slot};
use crate::cpu::{Bus, Cpu, Interrupt};
use crate::dma::Channel;
use crate::ppu::Ppu;

pub const CLOCKS_PER_LINE: u32 = 1364;
/// Each line loses this many clocks to WRAM refresh.
const REFRESH: u32 = 40;
/// Automatic joypad reading keeps $4212 bit 0 set for this long.
const AUTOJOY_CLOCKS: u32 = 4224;

/// Something no correct program does. Collected, not fatal: the caller
/// decides (the test runner fails the test).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// The program counter of the instruction.
    pub pc: u32,
    pub what: String,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Stats {
    pub instructions: u64,
    pub nmis: u64,
    pub irqs: u64,
    pub dmas: u64,
    pub dma_bytes: u64,
}

#[derive(Clone)]
pub struct Snes {
    pub cpu: Cpu,
    pub wram: Vec<u8>,
    /// Draw the picture (without, `ppu.frame` stays as it is; programs
    /// cannot tell).
    pub draw: bool,
    pub cart: Cart,
    pub ppu: Ppu,
    pub apu: Apu,
    pub dma: [Channel; 8],
    pub hdmaen: u8,
    /// Master clocks since reset.
    pub clock: u64,
    /// Frames completed (counted at the start of vertical blanking).
    pub frame: u64,
    pub stats: Stats,
    pub faults: Vec<Fault>,
    /// The first write that `ppu.lost_writes` counts: frame, line, PC.
    pub first_lost: Option<(u64, u32, u32)>,
    /// The buttons held on each pad, in $4218 order (B Y Select Start Up
    /// Down Left Right A X L R, from bit 15 down).
    pub pads: [u16; 4],
    pub(crate) open: u8,
    /// CPU cycles, and when the multiplier or divider started and is done.
    cycles: u64,
    math_start: u64,
    math_done: u64,
    inst: u32,
    // Beam position.
    pub h: u32,
    pub v: u32,
    refreshed: bool,
    hdma_done: bool,
    // CPU registers.
    nmitimen: u8,
    nmi_flag: bool,
    nmi_pending: bool,
    /// The stack pointer an injected NMI's handler returns to.
    injected_nmi: Option<u16>,
    irq_flag: bool,
    htime: u16,
    vtime: u16,
    h_fired: bool,
    fastrom: bool,
    wrio: u8,
    mul_a: u8,
    dividend: u16,
    quotient: u16,
    product: u16,
    joy: [u16; 4],
    joy_busy: u32,
    joy_latch: bool,
    joy_shift: [u16; 2],
    wmadd: u32,
}

fn hex(v: u32) -> String {
    format!("${:02x}:{:04x}", v >> 16, v & 0xffff)
}

impl Snes {
    /// A console with `rom` inserted, WRAM filled with `fill` (real
    /// hardware powers on with garbage, so tests use a non-zero value).
    pub fn new(rom: Vec<u8>, fill: u8) -> Result<Snes, String> {
        let cart = Cart::new(rom)?;
        let ppu = Ppu::new(cart.pal);
        let mut s = Snes {
            cpu: Cpu::default(),
            draw: true,
            wram: vec![fill; 0x20000],
            cart,
            ppu,
            apu: Apu::new(),
            dma: [Channel::default(); 8],
            hdmaen: 0,
            clock: 0,
            frame: 0,
            stats: Stats::default(),
            faults: Vec::new(),
            pads: [0; 4],
            open: 0,
            inst: 0,
            cycles: 0,
            math_start: 0,
            math_done: 0,
            first_lost: None,
            h: 0,
            v: 0,
            refreshed: false,
            hdma_done: false,
            nmitimen: 0,
            nmi_flag: false,
            nmi_pending: false,
            injected_nmi: None,
            irq_flag: false,
            htime: 0x1ff,
            vtime: 0x1ff,
            h_fired: false,
            fastrom: false,
            wrio: 0xff,
            mul_a: 0xff,
            dividend: 0xffff,
            quotient: 0,
            product: 0,
            joy: [0; 4],
            joy_busy: 0,
            joy_latch: false,
            joy_shift: [0; 2],
            wmadd: 0,
        };
        let mut cpu = std::mem::take(&mut s.cpu);
        cpu.reset(&mut s);
        s.cpu = cpu;
        Ok(s)
    }

    fn fault(&mut self, what: String) {
        if self.faults.len() < 32 {
            let pc = self.inst;
            if !self.faults.iter().any(|f| f.pc == pc && f.what == what) {
                self.faults.push(Fault { pc, what });
            }
        }
    }

    pub fn vblank_line(&self) -> u32 {
        if self.ppu.overscan() {
            240
        } else {
            225
        }
    }
    fn lines(&self) -> u32 {
        if self.cart.pal {
            312
        } else {
            262
        }
    }

    // ---- time ----

    pub(crate) fn tick(&mut self, n: u32) {
        self.clock += n as u64;
        self.h += n;
        self.joy_busy = self.joy_busy.saturating_sub(n);
        self.apu.run(n, self.cart.pal);
        if !self.refreshed && self.h >= 536 {
            self.refreshed = true;
            self.clock += REFRESH as u64;
            self.h += REFRESH;
            self.apu.run(REFRESH, self.cart.pal);
        }
        self.check_hv_irq();
        if !self.hdma_done && self.h >= 1104 {
            self.hdma_done = true;
            if self.v > 0 && self.v < self.vblank_line() && self.draw {
                self.ppu.render_line(self.v);
            }
            if self.v < self.vblank_line() && self.hdmaen != 0 {
                self.hdma_line();
            }
        }
        while self.h >= CLOCKS_PER_LINE {
            self.h -= CLOCKS_PER_LINE;
            self.next_line();
        }
    }

    fn check_hv_irq(&mut self) {
        if self.h_fired {
            return;
        }
        let at = |t: u16| t as u32 * 4 + 14;
        let hit = match self.nmitimen >> 4 & 3 {
            0 => false,
            1 => self.h >= at(self.htime),
            2 => self.v == self.vtime as u32 && self.h >= 10,
            _ => self.v == self.vtime as u32 && self.h >= at(self.htime),
        };
        if hit {
            self.h_fired = true;
            self.irq_flag = true;
        }
    }

    fn next_line(&mut self) {
        self.v += 1;
        self.refreshed = false;
        self.hdma_done = false;
        self.h_fired = false;
        if self.v == self.vblank_line() {
            self.frame += 1;
            self.nmi_flag = true;
            if self.nmitimen & 0x80 != 0 {
                self.nmi_pending = true;
            }
            self.ppu.start_vblank();
            if self.nmitimen & 1 != 0 {
                self.joy = self.pads;
                self.joy_busy = AUTOJOY_CLOCKS;
            }
        }
        if self.v >= self.lines() {
            self.v = 0;
            self.nmi_flag = false;
            self.ppu.start_frame();
            if self.hdmaen != 0 {
                self.hdma_init();
            }
        }
    }

    /// An NMI arrives now, whatever $4200 says (to try every moment). The
    /// screen's own NMI is left out if it comes before the handler returns: a
    /// console never has two so close together.
    pub fn inject_nmi(&mut self) {
        self.nmi_pending = true;
        self.injected_nmi = Some(self.cpu.s);
    }

    /// Runs one instruction, or takes a pending interrupt.
    pub fn step(&mut self) {
        let mut cpu = std::mem::take(&mut self.cpu);
        self.inst = cpu.pc24();
        if self.nmi_pending {
            self.nmi_pending = false;
            self.stats.nmis += 1;
            cpu.interrupt(self, Interrupt::Nmi);
        } else if self.irq_flag && cpu.p & crate::cpu::I == 0 {
            self.stats.irqs += 1;
            cpu.interrupt(self, Interrupt::Irq);
        } else {
            if self.irq_flag {
                // WAI also ends on a masked IRQ, without taking it.
                cpu.waiting = false;
            }
            if !cpu.waiting && !cpu.stopped {
                self.check_opcode(&cpu);
                self.stats.instructions += 1;
            }
            cpu.step(self);
        }
        if let Some(s) = self.injected_nmi {
            self.nmi_pending = false;
            if cpu.s >= s {
                self.injected_nmi = None;
            }
        }
        self.cpu = cpu;
    }

    fn check_opcode(&mut self, cpu: &Cpu) {
        let pc = cpu.pc24();
        let bank = pc >> 16;
        let off = pc & 0xffff;
        let ok = match bank {
            0x7e | 0x7f => true,
            _ if bank & 0x7f < 0x40 && off < 0x2000 => true,
            _ if bank & 0x7f < 0x40 && off < 0x6000 => false,
            _ => matches!(self.cart.slot(pc), Slot::Rom(_)),
        };
        if !ok {
            self.fault(format!("runs code at {}, which is not ROM or RAM", hex(pc)));
            return;
        }
        let name = match self.peek_bus(pc) {
            0x00 => "BRK",
            0x02 => "COP",
            0x42 => "WDM",
            0xdb => "STP",
            _ => return,
        };
        self.fault(format!("runs {name} at {}", hex(pc)));
    }

    /// Runs until vertical blanking starts (or the CPU stops).
    pub fn run_frame(&mut self) {
        let f = self.frame;
        while self.frame == f && !self.cpu.stopped {
            self.step();
        }
    }

    // ---- memory ----

    fn speed(&self, a: u32) -> u32 {
        let (bank, off) = (a >> 16, a & 0xffff);
        if bank & 0x40 != 0 || off >= 0x8000 {
            return if self.fastrom && bank & 0x80 != 0 { 6 } else { 8 };
        }
        match off {
            0x0000..=0x1fff | 0x6000..=0x7fff => 8,
            0x4000..=0x41ff => 12,
            _ => 6,
        }
    }

    /// A read without its clock cost (DMA charges its own).
    pub(crate) fn peek_bus(&mut self, a: u32) -> u8 {
        let (bank, off) = (a >> 16, a & 0xffff);
        if bank == 0x7e || bank == 0x7f {
            return self.wram[(a & 0x1ffff) as usize];
        }
        if bank & 0x40 == 0 {
            match off {
                0x0000..=0x1fff => return self.wram[off as usize],
                0x2100..=0x21ff => return self.read_b(off as u8),
                0x2000..=0x5fff => return self.read_reg(off),
                _ => {}
            }
        }
        match self.cart.slot(a) {
            Slot::Rom(i) => self.cart.rom[i],
            Slot::Sram(i) => self.cart.sram[i],
            Slot::Open => self.open,
        }
    }

    pub(crate) fn poke_bus(&mut self, a: u32, v: u8) {
        let (bank, off) = (a >> 16, a & 0xffff);
        if bank == 0x7e || bank == 0x7f {
            self.wram[(a & 0x1ffff) as usize] = v;
            return;
        }
        if bank & 0x40 == 0 {
            match off {
                0x0000..=0x1fff => {
                    self.wram[off as usize] = v;
                    return;
                }
                0x2100..=0x21ff => return self.write_b(off as u8, v),
                0x2000..=0x5fff => return self.write_reg(off, v),
                _ => {}
            }
        }
        match self.cart.slot(a) {
            Slot::Rom(_) => self.fault(format!("writes {v:02x} to ROM at {}", hex(a))),
            Slot::Sram(i) => self.cart.sram[i] = v,
            Slot::Open => self.fault(format!("writes {v:02x} to unmapped {}", hex(a))),
        }
    }

    /// Reads WRAM, ROM or save RAM without side effects, for debuggers and
    /// tests; registers read as 0.
    pub fn peek(&self, a: u32) -> u8 {
        let (bank, off) = (a >> 16, a & 0xffff);
        if bank == 0x7e || bank == 0x7f {
            return self.wram[(a & 0x1ffff) as usize];
        }
        if bank & 0x40 == 0 && off < 0x6000 {
            return if off < 0x2000 { self.wram[off as usize] } else { 0 };
        }
        match self.cart.slot(a) {
            Slot::Rom(i) => self.cart.rom[i],
            Slot::Sram(i) => self.cart.sram[i],
            Slot::Open => 0,
        }
    }
    pub fn peek16(&self, a: u32) -> u16 {
        self.peek(a) as u16 | (self.peek(a + 1) as u16) << 8
    }

    // ---- the B bus ($21xx) ----

    pub(crate) fn read_b(&mut self, r: u8) -> u8 {
        let v = match r {
            0x34..=0x3f => self.ppu.read(r, self.h, self.v, self.wrio & 0x80 != 0),
            0x40..=0x7f => Some(self.apu.read_port(r & 3)),
            0x80 => {
                let v = self.wram[self.wmadd as usize];
                self.wmadd = (self.wmadd + 1) & 0x1ffff;
                Some(v)
            }
            _ => None,
        };
        v.unwrap_or(self.open)
    }

    pub(crate) fn write_b(&mut self, r: u8, v: u8) {
        match r {
            0x00..=0x33 => {
                let blank = self.v >= self.vblank_line();
                let lost = self.ppu.lost_writes;
                self.ppu.write(r, v, blank);
                if self.ppu.lost_writes != lost && self.first_lost.is_none() {
                    self.first_lost = Some((self.frame, self.v, self.inst));
                }
            }
            0x40..=0x7f => self.apu.write_port(r & 3, v),
            0x80 => {
                self.wram[self.wmadd as usize] = v;
                self.wmadd = (self.wmadd + 1) & 0x1ffff;
            }
            0x81 => self.wmadd = self.wmadd & 0x1ff00 | v as u32,
            0x82 => self.wmadd = self.wmadd & 0x100ff | (v as u32) << 8,
            0x83 => self.wmadd = self.wmadd & 0x0ffff | (v as u32 & 1) << 16,
            _ => {}
        }
    }

    // ---- CPU registers ----

    fn read_reg(&mut self, off: u32) -> u8 {
        let open = self.open;
        match off {
            0x4016 | 0x4017 => {
                let i = (off & 1) as usize;
                let bit = if self.joy_latch {
                    self.pads[i] >> 15
                } else {
                    let b = self.joy_shift[i] >> 15;
                    // An official pad answers 1 after its 16 bits.
                    self.joy_shift[i] = self.joy_shift[i] << 1 | 1;
                    b
                } as u8;
                bit | if i == 1 { 0x1c } else { 0 } | open & if i == 1 { 0xe0 } else { 0xfc }
            }
            0x4210 => {
                let v = (self.nmi_flag as u8) << 7 | open & 0x70 | 2;
                self.nmi_flag = false;
                v
            }
            0x4211 => {
                let v = (self.irq_flag as u8) << 7 | open & 0x7f;
                self.irq_flag = false;
                v
            }
            0x4212 => {
                let vb = self.v >= self.vblank_line();
                let hb = self.h < 4 || self.h >= 1096;
                (vb as u8) << 7 | (hb as u8) << 6 | open & 0x3e | (self.joy_busy > 0) as u8
            }
            0x4213 => self.wrio,
            0x4214..=0x4217 => {
                if self.cycles < self.math_done {
                    self.fault(format!(
                        "reads ${off:04x} before the {} is done",
                        if self.math_done - self.math_start > 8 { "division" } else { "multiplication" }
                    ));
                }
                let w = if off < 0x4216 { self.quotient } else { self.product };
                (if off & 1 == 0 { w } else { w >> 8 }) as u8
            }
            0x4218..=0x421f => {
                let w = self.joy[(off as usize - 0x4218) / 2];
                (if off & 1 == 0 { w } else { w >> 8 }) as u8
            }
            0x4300..=0x437f => self.dma[(off >> 4 & 7) as usize].read(off as u8 & 15).unwrap_or(open),
            _ => open,
        }
    }

    fn write_reg(&mut self, off: u32, v: u8) {
        match off {
            0x4016 => {
                let latch = v & 1 != 0;
                if self.joy_latch && !latch {
                    self.joy_shift = [self.pads[0], self.pads[1]];
                }
                self.joy_latch = latch;
            }
            0x4200 => {
                // Turning NMI on during vertical blanking with the flag
                // still set requests one at once.
                if v & 0x80 != 0 && self.nmitimen & 0x80 == 0 && self.nmi_flag {
                    self.nmi_pending = true;
                }
                self.nmitimen = v;
                if v & 0x30 == 0 {
                    self.irq_flag = false;
                }
            }
            0x4201 => {
                if self.wrio & 0x80 != 0 && v & 0x80 == 0 {
                    self.ppu.latch(self.h, self.v);
                }
                self.wrio = v;
            }
            0x4202 => self.mul_a = v,
            0x4203 => {
                self.product = self.mul_a as u16 * v as u16;
                self.quotient = v as u16;
                (self.math_start, self.math_done) = (self.cycles, self.cycles + 8);
            }
            0x4204 => self.dividend = self.dividend & 0xff00 | v as u16,
            0x4205 => self.dividend = self.dividend & 0x00ff | (v as u16) << 8,
            0x4206 => {
                (self.math_start, self.math_done) = (self.cycles, self.cycles + 16);
                if v == 0 {
                    self.quotient = 0xffff;
                    self.product = self.dividend;
                } else {
                    self.quotient = self.dividend / v as u16;
                    self.product = self.dividend % v as u16;
                }
            }
            0x4207 => self.htime = self.htime & 0x100 | v as u16,
            0x4208 => self.htime = self.htime & 0xff | (v as u16 & 1) << 8,
            0x4209 => self.vtime = self.vtime & 0x100 | v as u16,
            0x420a => self.vtime = self.vtime & 0xff | (v as u16 & 1) << 8,
            0x420b => {
                if v != 0 {
                    self.run_dma(v);
                }
            }
            0x420c => self.hdmaen = v,
            0x420d => self.fastrom = v & 1 != 0,
            0x4300..=0x437f => self.dma[(off >> 4 & 7) as usize].write(off as u8 & 15, v),
            _ => {}
        }
    }
}

impl Bus for Snes {
    fn read(&mut self, a: u32) -> u8 {
        self.cycles += 1;
        let n = self.speed(a);
        self.tick(n);
        self.open = self.peek_bus(a);
        self.open
    }
    fn write(&mut self, a: u32, v: u8) {
        self.cycles += 1;
        let n = self.speed(a);
        self.tick(n);
        self.open = v;
        self.poke_bus(a, v);
    }
    fn idle(&mut self) {
        self.cycles += 1;
        self.tick(6);
    }
}
