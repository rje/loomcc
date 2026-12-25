//! Sounds and music as loomcc's runtime plays them: from WAV and MOD files.
//!
//! For `#embed "jump.wav" loomcc::sounds` and `#embed "tune.mod" loomcc::song`.

pub mod brr;
mod module;
#[cfg(test)]
mod tests;
mod wav;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// The sounds of a WAV or MOD file.
    Sounds,
    /// The notes of a MOD file.
    Song,
}

/// A sound before it is packed.
#[derive(Debug, Default)]
struct Sound {
    /// 16 bits.
    samples: Vec<i16>,
    /// It goes on from here after its end.
    repeat: Option<usize>,
    /// Samples in a second.
    rate: u32,
}

/// What the DSP calls 32 000 samples in a second.
const PITCH: u64 = 0x1000;

impl Sound {
    /// As crates/driver/runtime/sound.c takes it: how many bytes of blocks,
    /// the pitch, where it goes on ($ffff: it ends), and the blocks. All low byte
    /// first.
    fn pack(&self) -> Vec<u8> {
        if self.samples.is_empty() {
            return vec![0; 6];
        }
        let (blocks, repeat) = brr::pack(&self.samples, self.repeat);
        let pitch = (self.rate as u64 * PITCH / 32000).min(0x3fff) as u16;
        let head = [blocks.len() as u16, pitch, repeat.map_or(0xffff, |r| r as u16)];
        [head.iter().flat_map(|w| w.to_le_bytes()).collect(), blocks].concat()
    }
}

/// The sound unit has 64 KB, some of which the runtime needs.
const MOST: usize = 0xf800;

pub fn convert(file: &[u8], part: Part) -> Result<Vec<u8>, String> {
    let is_wav = file.starts_with(b"RIFF");
    let out = match part {
        Part::Sounds if is_wav => {
            let sound = wav::read(file)?;
            if sound.samples.len() > MOST / 9 * 16 {
                return Err(too_long(sound.samples.len() / 16 * 9));
            }
            sound.pack()
        }
        Part::Sounds => module::Module::read(file)?.sounds.iter().flat_map(|s| s.pack()).collect(),
        Part::Song if is_wav => return Err("a WAV file is a sound; loomcc::song wants a MOD file".into()),
        Part::Song => module::Module::read(file)?.song()?,
    };
    if part == Part::Sounds && out.len() > MOST {
        return Err(too_long(out.len()));
    }
    Ok(out)
}

fn too_long(bytes: usize) -> String {
    format!("the sound takes {bytes} bytes, and the sound unit has room for {MOST}: make it shorter, or save it with fewer samples in a second")
}
