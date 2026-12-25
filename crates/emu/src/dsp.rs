//! The sound chip: 32 000 times a second, eight voices to two channels.
//!
//! Samples, pitch, envelopes, noise and volumes are as on the console. Between
//! samples it takes a straight line where the console takes a smoother one, and
//! there is no echo and no pitch modulation: it tells what a program plays and
//! when, not how a console's music sounds to the last bit.

/// Samples between two steps of an envelope, by rate.
const RATES: [u32; 32] =
    [0, 2048, 1536, 1280, 1024, 768, 640, 512, 384, 320, 256, 192, 160, 128, 96, 80, 64, 48, 40, 32, 24, 20, 16, 12, 10, 8, 6, 5, 4, 3, 2, 1];

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Phase {
    Attack,
    Decay,
    Sustain,
    #[default]
    Release,
}

#[derive(Clone, Default)]
struct Voice {
    /// The next block, and the samples of this one that are left.
    addr: u16,
    block: [i32; 16],
    at: usize,
    /// The last block ended the sound.
    over: bool,
    /// The two samples decoded last, for the DSP's filters.
    last: i32,
    before: i32,
    /// The two samples it is between, and how far (4096: at the second).
    from: i32,
    to: i32,
    part: u32,
    envelope: i32,
    phase: Phase,
    /// Samples until it begins.
    wait: u8,
}

#[derive(Clone)]
pub struct Dsp {
    pub regs: [u8; 128],
    voices: [Voice; 8],
    /// Written to KON and not seen yet.
    start: Option<u8>,
    count: u32,
    noise: u16,
    /// Left and right, one after the other, while `record` is on.
    pub sound: Vec<i16>,
    pub record: bool,
    /// Which voices have been started, and at which sample: for tests.
    pub started: Vec<(u64, u8)>,
    pub time: u64,
}

impl Default for Dsp {
    fn default() -> Self {
        let mut regs = [0; 128];
        // Muted at power-on.
        regs[0x6c] = 0xe0;
        Dsp { regs, voices: Default::default(), start: None, count: 0, noise: 0x4000, sound: vec![], record: false, started: vec![], time: 0 }
    }
}

impl Voice {
    fn decode(&mut self, ram: &[u8], bit: u8, ended: &mut u8, repeat: u16) {
        let byte = |a: u16| ram[a as usize];
        let head = byte(self.addr);
        let (shift, filter) = (head >> 4, head >> 2 & 3);
        for k in 0..16u16 {
            let b = byte(self.addr.wrapping_add(1 + k / 2)) as i8 as i32;
            let n = if k % 2 == 0 { b >> 4 } else { b << 28 >> 28 };
            let s = if shift <= 12 { (n << shift) >> 1 } else { (n >> 3) << 11 };
            let (p, q) = (self.last, self.before);
            let s = s + match filter {
                0 => 0,
                1 => p + (-p >> 4),
                2 => 2 * p + ((-3 * p) >> 5) - q + (q >> 4),
                _ => 2 * p + ((-13 * p) >> 6) - q + ((3 * q) >> 4),
            };
            let s = ((s.clamp(-0x8000, 0x7fff) << 1) as i16 >> 1) as i32;
            (self.before, self.last) = (self.last, s);
            self.block[k as usize] = s;
        }
        self.at = 0;
        self.addr = self.addr.wrapping_add(9);
        if head & 1 != 0 {
            *ended |= bit;
            if head & 2 != 0 {
                self.addr = repeat;
            } else {
                self.over = true;
            }
        }
    }
}

impl Dsp {
    pub fn read(&self, a: u8) -> u8 {
        self.regs[a as usize & 0x7f]
    }

    pub fn write(&mut self, a: u8, v: u8) {
        if a >= 0x80 {
            return;
        }
        self.regs[a as usize] = match a {
            // Any write clears ENDX.
            0x7c => 0,
            0x4c => {
                self.start = Some(v);
                v
            }
            _ => v,
        };
    }

    /// Is it time for a step of this rate?
    fn step(&self, rate: u8) -> bool {
        rate != 0 && self.count % RATES[rate as usize & 31] == 0
    }

    fn envelope(&self, v: &Voice, r: &[u8]) -> (i32, Phase) {
        let mut e = v.envelope;
        let mut phase = v.phase;
        if phase == Phase::Release {
            return ((e - 8).max(0), phase);
        }
        if r[5] & 0x80 == 0 {
            // GAIN: at once, or one of four ways to go there.
            let g = r[7];
            if g & 0x80 == 0 {
                return ((g as i32 & 0x7f) * 16, phase);
            }
            if self.step(g & 31) {
                e += match g >> 5 & 3 {
                    0 => -32,
                    1 => -((e - 1) >> 8) - 1,
                    2 => 32,
                    _ if e < 0x600 => 32,
                    _ => 8,
                };
            }
            return (e.clamp(0, 0x7ff), phase);
        }
        let fall = |e: i32| e - ((e - 1) >> 8) - 1;
        match phase {
            Phase::Attack => {
                let rate = (r[5] & 15) * 2 + 1;
                if self.step(rate) {
                    e += if rate == 31 { 1024 } else { 32 };
                }
                if e >= 0x7e0 {
                    phase = Phase::Decay;
                }
            }
            Phase::Decay => {
                if self.step((r[5] >> 4 & 7) * 2 + 16) {
                    e = fall(e);
                }
                if e >> 8 <= (r[6] >> 5) as i32 {
                    phase = Phase::Sustain;
                }
            }
            _ => {
                if self.step(r[6] & 31) {
                    e = fall(e);
                }
            }
        }
        (e.clamp(0, 0x7ff), phase)
    }

    /// One sample for each ear.
    pub fn run(&mut self, ram: &[u8]) {
        self.time += 1;
        self.count = (self.count + 1) % 30720;
        let flags = self.regs[0x6c];
        if self.step(flags & 31) {
            let bit = (self.noise ^ self.noise >> 1) & 1;
            self.noise = self.noise >> 1 | bit << 14;
        }
        // KON and KOFF are looked at every other sample.
        let stop = self.regs[0x5c];
        let start = if self.time % 2 == 0 { self.start.take().unwrap_or(0) } else { 0 };
        if start != 0 {
            self.started.push((self.time, start));
        }
        let mut ended = self.regs[0x7c] & !start;
        let mut out = [0i32; 2];
        let mut voices = std::mem::take(&mut self.voices);
        for (n, v) in voices.iter_mut().enumerate() {
            let bit = 1u8 << n;
            let r: [u8; 10] = self.regs[16 * n..16 * n + 10].try_into().unwrap();
            let entry = (self.regs[0x5d] as usize * 256 + r[4] as usize * 4) & 0xffff;
            let word = |a: usize| u16::from_le_bytes([ram[a & 0xffff], ram[(a + 1) & 0xffff]]);
            if start & bit != 0 {
                *v = Voice { addr: word(entry), at: 16, wait: 5, phase: Phase::Attack, part: 0x2000, ..Voice::default() };
            }
            if v.wait > 0 {
                v.wait -= 1;
                continue;
            }
            if stop & bit != 0 || flags & 0x80 != 0 {
                v.phase = Phase::Release;
            }
            if flags & 0x80 != 0 {
                v.envelope = 0;
            }
            v.part += (r[2] as u32 | (r[3] as u32 & 0x3f) << 8).min(0x3fff);
            while v.part >= 0x1000 {
                v.part -= 0x1000;
                if v.at == 16 && !v.over {
                    v.decode(ram, bit, &mut ended, word(entry + 2));
                }
                v.from = v.to;
                v.to = if v.at < 16 { v.block[v.at] } else { 0 };
                v.at = (v.at + 1).min(16);
            }
            if v.over && v.at == 16 {
                (v.envelope, v.phase) = (0, Phase::Release);
            }
            (v.envelope, v.phase) = self.envelope(v, &r);
            let s = match self.regs[0x3d] & bit {
                0 => v.from + (((v.to - v.from) * v.part as i32) >> 12),
                _ => (self.noise << 1) as i16 as i32 >> 1,
            };
            let s = ((s * v.envelope) >> 11) << 1;
            self.regs[16 * n + 8] = (v.envelope >> 4) as u8;
            self.regs[16 * n + 9] = (s >> 8) as u8;
            for (ear, out) in out.iter_mut().enumerate() {
                *out = (*out + ((s * (r[ear] as i8 as i32)) >> 7)).clamp(-0x8000, 0x7fff);
            }
        }
        self.voices = voices;
        self.regs[0x7c] = ended;
        if self.record {
            for (ear, out) in out.into_iter().enumerate() {
                let main = self.regs[0x0c + 16 * ear] as i8 as i32;
                let s = if flags & 0x40 != 0 { 0 } else { ((out * main) >> 7).clamp(-0x8000, 0x7fff) };
                self.sound.push(s as i16);
            }
        }
    }
}
