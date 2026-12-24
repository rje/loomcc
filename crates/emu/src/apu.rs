//! The sound module as the main CPU sees it: the four ports, the sound CPU,
//! its RAM and timers. The boot loader is simulated (its protocol, not its
//! code), and the DSP keeps its registers but makes no sound.

use crate::spc700::{Spc700, SpcBus};

const SPC_HZ: u64 = 1_024_000;

/// The boot loader's state.
#[derive(Clone, Copy, PartialEq)]
enum Boot {
    /// Waiting for the first $CC.
    Ready,
    /// Waiting for index 0 of a block.
    Block,
    /// Taking bytes; the next index.
    Data(u8),
    Done,
}

#[derive(Clone)]
struct Mem {
    ram: Vec<u8>,
    /// What the main CPU wrote, and what the sound CPU wrote.
    to_spc: [u8; 4],
    to_cpu: [u8; 4],
    dsp_addr: u8,
    dsp: [u8; 128],
    control: u8,
    target: [u8; 3],
    stage: [u8; 3],
    out: [u8; 3],
    clock: u32,
}

#[derive(Clone)]
pub struct Apu {
    pub cpu: Spc700,
    mem: Mem,
    boot: Boot,
    addr: u16,
    /// Port 0 at the last poll: the loader needs a moment to notice.
    seen: u8,
    /// Sound CPU cycles owed, in units of 1/master-clock-rate.
    debt: u64,
    ready: i64,
}

impl Mem {
    fn timers(&mut self, cycles: u32) {
        for _ in 0..cycles {
            self.clock = self.clock.wrapping_add(1);
            for t in 0..3 {
                let period = if t == 2 { 16 } else { 128 };
                if self.clock % period == 0 && self.control & 1 << t != 0 {
                    self.stage[t] = self.stage[t].wrapping_add(1);
                    if self.stage[t] == self.target[t] {
                        self.stage[t] = 0;
                        self.out[t] = (self.out[t] + 1) & 15;
                    }
                }
            }
        }
    }
}

impl SpcBus for Mem {
    fn read(&mut self, a: u16) -> u8 {
        match a {
            0xf2 => self.dsp_addr,
            0xf3 => self.dsp[self.dsp_addr as usize & 0x7f],
            0xf4..=0xf7 => self.to_spc[a as usize - 0xf4],
            0xfd..=0xff => std::mem::take(&mut self.out[a as usize - 0xfd]),
            0xf0 | 0xf1 | 0xfa..=0xfc => 0,
            _ => self.ram[a as usize],
        }
    }
    fn write(&mut self, a: u16, v: u8) {
        self.ram[a as usize] = v;
        match a {
            0xf1 => {
                for t in 0..3 {
                    if v & 1 << t != 0 && self.control & 1 << t == 0 {
                        self.stage[t] = 0;
                        self.out[t] = 0;
                    }
                }
                if v & 0x10 != 0 {
                    self.to_spc[..2].fill(0);
                }
                if v & 0x20 != 0 {
                    self.to_spc[2..].fill(0);
                }
                self.control = v;
            }
            0xf2 => self.dsp_addr = v,
            0xf3 if self.dsp_addr < 0x80 => {
                // Any write clears ENDX.
                self.dsp[self.dsp_addr as usize] = if self.dsp_addr == 0x7c { 0 } else { v };
            }
            0xf4..=0xf7 => self.to_cpu[a as usize - 0xf4] = v,
            0xfa..=0xfc => self.target[a as usize - 0xfa] = v,
            _ => {}
        }
    }
}

impl Default for Apu {
    fn default() -> Self {
        Self::new()
    }
}

impl Apu {
    pub fn new() -> Apu {
        let mut a = Apu {
            cpu: Spc700::default(),
            mem: Mem {
                ram: vec![0; 0x10000],
                to_spc: [0; 4],
                to_cpu: [0; 4],
                dsp_addr: 0,
                dsp: [0; 128],
                control: 0x80,
                target: [0; 3],
                stage: [0; 3],
                out: [0; 3],
                clock: 0,
            },
            boot: Boot::Done,
            addr: 0,
            seen: 0,
            debt: 0,
            ready: 0,
        };
        a.start_boot();
        a
    }

    fn start_boot(&mut self) {
        self.boot = Boot::Ready;
        self.mem.to_cpu[0] = 0xaa;
        self.mem.to_cpu[1] = 0xbb;
        self.seen = self.mem.to_spc[0];
    }

    pub fn ram(&self) -> &[u8] {
        &self.mem.ram
    }
    /// The DSP's registers as last written.
    pub fn dsp(&self) -> &[u8; 128] {
        &self.mem.dsp
    }
    /// True once an uploaded program is running.
    pub fn running(&self) -> bool {
        self.boot == Boot::Done
    }

    pub(crate) fn read_port(&self, n: u8) -> u8 {
        self.mem.to_cpu[n as usize]
    }
    pub(crate) fn write_port(&mut self, n: u8, v: u8) {
        self.mem.to_spc[n as usize] = v;
    }

    pub(crate) fn run(&mut self, clocks: u32, pal: bool) {
        self.debt += clocks as u64 * SPC_HZ;
        let hz = if pal { 21_281_370 } else { 21_477_272 };
        if self.debt < hz {
            return;
        }
        self.ready += (self.debt / hz) as i64;
        self.debt %= hz;
        while self.ready > 0 {
            let n = if self.boot == Boot::Done { self.cpu.step(&mut self.mem) } else { self.poll_boot() };
            self.mem.timers(n);
            self.ready -= n as i64;
            if self.boot == Boot::Done && self.cpu.pc == 0xffc0 && self.mem.control & 0x80 != 0 {
                self.start_boot();
            }
        }
    }

    fn poll_boot(&mut self) -> u32 {
        let p = self.mem.to_spc;
        // A 16-bit store writes port 0 just before port 1, so act on a value
        // only when it was already there at the previous poll.
        let steady = p[0] == self.seen;
        self.seen = p[0];
        if steady {
            match self.boot {
                Boot::Ready if p[0] == 0xcc => self.command(p),
                Boot::Block if p[0] == 0 => self.take(0, p),
                Boot::Data(i) if p[0] == i => self.take(i, p),
                Boot::Data(i) if (i.wrapping_sub(p[0]) as i8) < 0 => self.command(p),
                _ => {}
            }
        }
        12
    }
    fn take(&mut self, i: u8, p: [u8; 4]) {
        self.mem.ram[self.addr as usize] = p[1];
        self.addr = self.addr.wrapping_add(1);
        self.mem.to_cpu[0] = i;
        self.boot = Boot::Data(i.wrapping_add(1));
    }
    fn command(&mut self, p: [u8; 4]) {
        self.addr = p[2] as u16 | (p[3] as u16) << 8;
        self.mem.to_cpu[0] = p[0];
        if p[1] != 0 {
            self.boot = Boot::Block;
        } else {
            self.boot = Boot::Done;
            self.cpu = Spc700 { pc: self.addr, sp: 0xef, p: 0x02, ..Spc700::default() };
        }
    }
}
