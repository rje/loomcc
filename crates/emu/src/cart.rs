//! The cartridge: ROM image, mapping and save RAM.

use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mapping {
    LoRom,
    HiRom,
}

#[derive(Clone)]
pub struct Cart {
    /// Shared by copies of the console.
    pub rom: Rc<[u8]>,
    pub sram: Vec<u8>,
    pub mapping: Mapping,
    pub pal: bool,
}

pub enum Slot {
    Rom(usize),
    Sram(usize),
    Open,
}

impl Cart {
    pub fn new(mut rom: Vec<u8>) -> Result<Cart, String> {
        // A copier header makes the size 512 bytes more than whole banks.
        if rom.len() % 0x8000 == 512 {
            rom.drain(..512);
        }
        if rom.len() < 0x8000 {
            return Err(format!("not a SNES ROM: {} bytes", rom.len()));
        }
        let score = |base: usize, hi: bool| -> i32 {
            let Some(h) = rom.get(base..base + 0x40) else { return -1 };
            let mut s = 0;
            let w = |i: usize| h[i] as u16 | (h[i + 1] as u16) << 8;
            // Map mode, then checksum and complement, then the reset vector.
            s += if (h[0x15] & 0x0f == 1) == hi { 4 } else { 0 };
            s += if w(0x1c) ^ w(0x1e) == 0xffff { 4 } else { 0 };
            s += if w(0x3c) >= 0x8000 { 2 } else { -4 };
            s
        };
        let mapping = if score(0xffc0, true) > score(0x7fc0, false) { Mapping::HiRom } else { Mapping::LoRom };
        let base = if mapping == Mapping::HiRom { 0xffc0 } else { 0x7fc0 };
        let sram = match rom[base + 0x18] {
            0 => 0,
            n => 1024usize << n.min(7),
        };
        let pal = matches!(rom[base + 0x19], 2..=12);
        Ok(Cart { rom: rom.into(), sram: vec![0; sram], mapping, pal })
    }

    fn mirror(&self, a: usize) -> usize {
        if a < self.rom.len() {
            a
        } else {
            a % self.rom.len()
        }
    }

    /// What the cartridge decodes at an address outside the system area
    /// ($0000-$5FFF of banks $00-$3F and $80-$BF) and WRAM.
    pub fn slot(&self, addr: u32) -> Slot {
        let bank = (addr >> 16) as usize & 0x7f;
        let a = addr as usize & 0xffff;
        match self.mapping {
            Mapping::LoRom => {
                if (0x70..0x7e).contains(&bank) && a < 0x8000 && !self.sram.is_empty() {
                    Slot::Sram(((bank - 0x70) << 15 | a) % self.sram.len())
                } else if a >= 0x8000 || bank >= 0x40 {
                    Slot::Rom(self.mirror(bank << 15 | a & 0x7fff))
                } else {
                    Slot::Open
                }
            }
            Mapping::HiRom => {
                if bank < 0x40 && (0x6000..0x8000).contains(&a) {
                    if bank >= 0x20 && !self.sram.is_empty() {
                        Slot::Sram(((bank - 0x20) << 13 | (a - 0x6000)) % self.sram.len())
                    } else {
                        Slot::Open
                    }
                } else if a >= 0x8000 || bank >= 0x40 {
                    Slot::Rom(self.mirror((bank & 0x3f) << 16 | a))
                } else {
                    Slot::Open
                }
            }
        }
    }
}
