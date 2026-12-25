//! A SNES emulator for running compiled ROMs: the test suite's `rom` mode,
//! benchmarks and screen comparisons. It aims at correct results and
//! faithful master-clock counts for the CPU, and reports what a correct
//! program never does (see [`snes::Fault`]). The sound is close to a console's, not
//! equal (see [`dsp`]).

pub mod apu;
pub mod cart;
pub mod cpu;
pub mod dma;
pub mod dsp;
pub mod pads;
pub mod ppu;
pub mod profile;
pub mod snes;
pub mod spc700;

pub use pads::Mouse;
pub use snes::{Fault, Snes, Stats};
