//! MOD files: music of the Amiga's trackers, which all of today's still write.

use crate::Sound;

const ROWS: usize = 64;

#[derive(Clone, Copy, Default)]
struct Cell {
    sound: u8,
    /// How long the Amiga held a sample; 0: no note.
    period: u16,
    effect: u8,
    with: u8,
}

pub struct Module {
    channels: usize,
    orders: Vec<u8>,
    restart: u8,
    /// Rows of cells, by pattern.
    patterns: Vec<Vec<Cell>>,
    pub sounds: Vec<Sound>,
    /// Volume (to 64) and fine tuning (in eighths of a semitone).
    settings: Vec<(u8, i8)>,
}

impl Module {
    pub fn read(file: &[u8]) -> Result<Module, String> {
        const SHORT: &str = "the file ends too early";
        let channels = match file.get(1080..1084) {
            Some(b"M.K." | b"M!K!" | b"FLT4" | b"4CHN") => 4,
            Some([n @ b'1'..=b'8', b'C', b'H', b'N']) => (n - b'0') as usize,
            Some([_, _, b'C', b'H']) => return Err("the SNES can play 8 channels; this module has more".into()),
            _ => return Err("this is no WAV file, and no MOD file with 31 samples".into()),
        };
        let length = file[950] as usize;
        if length == 0 || length > 128 {
            return Err("the file is damaged".into());
        }
        let count = *file[952..1080].iter().max().unwrap() as usize + 1;
        let size = ROWS * channels * 4;
        let cell = |b: &[u8]| Cell { sound: (b[0] & 0x10) | b[2] >> 4, period: (b[0] as u16 & 15) << 8 | b[1] as u16, effect: b[2] & 15, with: b[3] };
        let patterns: Vec<Vec<Cell>> = file.get(1084..1084 + count * size).ok_or(SHORT)?.chunks(size).map(|p| p.chunks(4).map(cell).collect()).collect();
        let orders = file[952..952 + length].to_vec();
        let mut used = [false; 32];
        orders.iter().flat_map(|&p| &patterns[p as usize]).for_each(|c| used[c.sound as usize] = true);
        let mut data = &file[1084 + count * size..];
        let (mut sounds, mut settings) = (vec![], vec![]);
        for (n, h) in file[20..950].chunks(30).enumerate() {
            let words = |at: usize| (h[at] as usize) << 9 | (h[at + 1] as usize) << 1;
            let (length, start, repeats) = (words(22), words(26), words(28));
            // (Many files lack the end of the last one.)
            let (this, rest) = data.split_at(length.min(data.len()));
            data = rest;
            let tune = ((h[24] << 4) as i8) >> 4;
            settings.push((h[25].min(64), tune));
            let end = start + repeats;
            let repeat = (repeats > 2 && start < this.len()).then_some(start);
            let kept = if repeat.is_some() { &this[..end.min(this.len())] } else { this };
            let samples = if used[n + 1] && kept.len() > 2 { kept.iter().map(|&b| (b as i8 as i16) << 8).collect() } else { vec![] };
            sounds.push(Sound { samples, repeat, rate: 8287 });
        }
        let restart = if (file[951] as usize) < length { file[951] } else { 0 };
        Ok(Module { channels, orders, restart, patterns, sounds, settings })
    }

    /// As crates/driver/runtime/music.c plays it. All numbers low byte first:
    ///
    /// - the number of channels, of places in the order, and the place where it
    ///   starts again; a zero
    /// - a pitch for each period from 512 to 1023, times 16
    /// - for each of 31 sounds its tuning (32768: none) and its volume
    /// - for 128 places in the order where the pattern starts in the song
    /// - the patterns, by row: a byte with a bit for each channel that has
    ///   something; for each of these its sound, + $20 with a period, + $40
    ///   with an effect; the period, the effect and its number
    pub fn song(&self) -> Result<Vec<u8>, String> {
        let mut out = vec![self.channels as u8, self.orders.len() as u8, self.restart, 0];
        let word = |out: &mut Vec<u8>, w: usize| out.extend((w as u16).to_le_bytes());
        // The Amiga played 3546895 / period samples in a second.
        (512..1024).for_each(|p| word(&mut out, (3546895 * 16 * 128 / 1000 + p / 2) / p));
        for (volume, tune) in &self.settings {
            word(&mut out, (32768.0 * 2f64.powf(-*tune as f64 / 96.0)).round() as usize);
            word(&mut out, *volume as usize);
        }
        let places = out.len();
        let mut at = places + 256;
        let mut packed: Vec<u8> = vec![];
        let mut starts = vec![0; self.patterns.len()];
        for (n, p) in self.patterns.iter().enumerate() {
            if !self.orders.contains(&(n as u8)) {
                continue;
            }
            starts[n] = at;
            let from = packed.len();
            for row in p.chunks(self.channels) {
                let mut mask = 0;
                let mut events = vec![];
                for (k, c) in row.iter().enumerate() {
                    let effect = c.effect != 0 || c.with != 0;
                    if c.sound == 0 && c.period == 0 && !effect {
                        continue;
                    }
                    mask |= 1 << k;
                    events.push(c.sound | ((c.period != 0) as u8 * 0x20) | (effect as u8 * 0x40));
                    if c.period != 0 {
                        events.extend(c.period.clamp(28, 2047).to_le_bytes());
                    }
                    if effect {
                        events.extend([c.effect, c.with]);
                    }
                }
                packed.push(mask);
                packed.extend(events);
            }
            at += packed.len() - from;
        }
        if at > 0xffff {
            return Err(format!("the song takes {at} bytes; one can have 65535"));
        }
        for k in 0..128 {
            word(&mut out, self.orders.get(k).map_or(0, |&p| starts[p as usize]));
        }
        Ok([out, packed].concat())
    }
}
