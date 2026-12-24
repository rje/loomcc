//! General-purpose DMA and HDMA.

use crate::snes::Snes;

#[derive(Clone, Copy, Default)]
pub struct Channel {
    pub ctrl: u8,
    pub bbus: u8,
    pub addr: u16,
    pub bank: u8,
    /// The byte count, or the HDMA indirect address.
    pub count: u16,
    pub ibank: u8,
    pub table: u16,
    pub line: u8,
    pub unused: u8,
    // HDMA state for the frame.
    active: bool,
    transfer: bool,
}

/// B-bus offsets for each transfer mode.
const PATTERN: [&[u8]; 8] = [&[0], &[0, 1], &[0, 0], &[0, 0, 1, 1], &[0, 1, 2, 3], &[0, 1, 0, 1], &[0, 0], &[0, 0, 1, 1]];

impl Channel {
    pub fn read(&self, r: u8) -> Option<u8> {
        Some(match r {
            0 => self.ctrl,
            1 => self.bbus,
            2 => self.addr as u8,
            3 => (self.addr >> 8) as u8,
            4 => self.bank,
            5 => self.count as u8,
            6 => (self.count >> 8) as u8,
            7 => self.ibank,
            8 => self.table as u8,
            9 => (self.table >> 8) as u8,
            10 => self.line,
            11 | 15 => self.unused,
            _ => return None,
        })
    }
    pub fn write(&mut self, r: u8, v: u8) {
        let lo = |w: u16| (w & 0xff00) | v as u16;
        let hi = |w: u16| (w & 0x00ff) | (v as u16) << 8;
        match r {
            0 => self.ctrl = v,
            1 => self.bbus = v,
            2 => self.addr = lo(self.addr),
            3 => self.addr = hi(self.addr),
            4 => self.bank = v,
            5 => self.count = lo(self.count),
            6 => self.count = hi(self.count),
            7 => self.ibank = v,
            8 => self.table = lo(self.table),
            9 => self.table = hi(self.table),
            10 => self.line = v,
            11 | 15 => self.unused = v,
            _ => {}
        }
    }
}

impl Snes {
    fn dma_byte(&mut self, abus: u32, bbus: u8, to_a: bool) {
        self.tick(8);
        // The A bus cannot reach the B bus or the CPU's own registers.
        let off = abus & 0xffff;
        let blocked = abus & 0x40_0000 == 0 && matches!(off, 0x2100..=0x21ff | 0x4000..=0x41ff | 0x4200..=0x437f);
        if to_a {
            let v = self.read_b(bbus);
            if !blocked {
                self.poke_bus(abus, v);
            }
        } else {
            let v = if blocked { self.open } else { self.peek_bus(abus) };
            self.write_b(bbus, v);
        }
    }

    pub(crate) fn run_dma(&mut self, mask: u8) {
        self.tick(16);
        for n in 0..8 {
            if mask & 1 << n == 0 {
                continue;
            }
            self.tick(8);
            self.stats.dmas += 1;
            let c = self.dma[n];
            let pat = PATTERN[(c.ctrl & 7) as usize];
            let mut i = 0;
            loop {
                let c = self.dma[n];
                self.dma_byte((c.bank as u32) << 16 | c.addr as u32, c.bbus.wrapping_add(pat[i % pat.len()]), c.ctrl & 0x80 != 0);
                self.stats.dma_bytes += 1;
                i += 1;
                let c = &mut self.dma[n];
                match c.ctrl >> 3 & 3 {
                    0 => c.addr = c.addr.wrapping_add(1),
                    2 => c.addr = c.addr.wrapping_sub(1),
                    _ => {}
                }
                c.count = c.count.wrapping_sub(1);
                if c.count == 0 {
                    break;
                }
            }
        }
    }

    fn hdma_fetch(&mut self, n: usize) -> u8 {
        let c = &mut self.dma[n];
        let a = (c.bank as u32) << 16 | c.table as u32;
        c.table = c.table.wrapping_add(1);
        self.tick(8);
        self.peek_bus(a)
    }

    fn hdma_reload(&mut self, n: usize) {
        self.dma[n].line = self.hdma_fetch(n);
        self.dma[n].active = self.dma[n].line != 0;
        self.dma[n].transfer = self.dma[n].active;
        if self.dma[n].ctrl & 0x40 != 0 && self.dma[n].active {
            let lo = self.hdma_fetch(n) as u16;
            self.dma[n].count = lo | (self.hdma_fetch(n) as u16) << 8;
        }
    }

    pub(crate) fn hdma_init(&mut self) {
        for n in 0..8 {
            self.dma[n].active = false;
            self.dma[n].transfer = false;
            if self.hdmaen & 1 << n != 0 {
                self.dma[n].table = self.dma[n].addr;
                self.hdma_reload(n);
            }
        }
    }

    pub(crate) fn hdma_line(&mut self) {
        for n in 0..8 {
            if self.hdmaen & 1 << n == 0 || !self.dma[n].active {
                continue;
            }
            if self.dma[n].transfer {
                let c = self.dma[n];
                for &o in PATTERN[(c.ctrl & 7) as usize] {
                    let c = &mut self.dma[n];
                    let a = if c.ctrl & 0x40 != 0 {
                        let a = (c.ibank as u32) << 16 | c.count as u32;
                        c.count = c.count.wrapping_add(1);
                        a
                    } else {
                        let a = (c.bank as u32) << 16 | c.table as u32;
                        c.table = c.table.wrapping_add(1);
                        a
                    };
                    let (b, to_a) = (c.bbus.wrapping_add(o), c.ctrl & 0x80 != 0);
                    self.dma_byte(a, b, to_a);
                }
            }
            let c = &mut self.dma[n];
            c.line = c.line.wrapping_sub(1);
            c.transfer = c.line & 0x80 != 0;
            if c.line & 0x7f == 0 {
                self.hdma_reload(n);
            }
        }
    }
}
