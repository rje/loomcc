//! WAV files.

use crate::Sound;

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn half(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

pub fn read(file: &[u8]) -> Result<Sound, String> {
    const DAMAGED: &str = "the file is damaged";
    if file.get(8..12) != Some(b"WAVE") {
        return Err("this is not a WAV file".into());
    }
    let mut rest = &file[12..];
    let (mut format, mut data, mut repeat) = (None, None, None);
    while let (Some(name), Some(n)) = (rest.get(..4), word(rest, 4)) {
        let n = n as usize;
        // (Some programs leave the length of the last part open.)
        let part = &rest[8..rest.len().min(8 + n.min(rest.len()))];
        match name {
            b"fmt " => format = Some(part),
            b"data" => data = Some(part),
            // One loop: its first and last sample.
            b"smpl" if word(part, 28).is_some_and(|loops| loops > 0) => repeat = word(part, 44).zip(word(part, 48)),
            _ => {}
        }
        rest = rest.get(8 + n + n % 2..).unwrap_or(&[]);
    }
    let format = format.ok_or(DAMAGED)?;
    let header = || Some((half(format, 0)?, half(format, 2)? as usize, word(format, 4)?, half(format, 14)? as usize));
    let (kind, channels, rate, bits) = header().ok_or(DAMAGED)?;
    let kind = if kind == 0xfffe { half(format, 24).unwrap_or(kind) } else { kind };
    if kind != 1 || !matches!(bits, 8 | 16 | 24 | 32) || channels == 0 {
        return Err("only WAV files with plain samples (PCM) of 8, 16, 24 or 32 bits can be read".into());
    }
    let bytes = bits / 8;
    let sample = |b: &[u8]| match bytes {
        1 => (b[0] as i32 - 128) << 8,
        n => i16::from_le_bytes([b[n - 2], b[n - 1]]) as i32,
    };
    let frames = data.ok_or(DAMAGED)?.chunks_exact(bytes * channels);
    let mut samples: Vec<i16> = frames.map(|f| (f.chunks_exact(bytes).map(sample).sum::<i32>() / channels as i32) as i16).collect();
    if samples.is_empty() {
        return Err("there is no sound in the file".into());
    }
    let repeat = repeat.map(|(a, b)| (a as usize, b as usize + 1)).filter(|&(a, b)| a < b && b <= samples.len());
    if let Some((_, end)) = repeat {
        samples.truncate(end);
    }
    Ok(Sound { samples, repeat: repeat.map(|r| r.0), rate })
}
