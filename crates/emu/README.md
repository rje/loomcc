# loomcc-emu

A SNES emulator for testing compiled programs. It runs a ROM without a window,
as fast as it can, and says what the program did wrong.

```sh
cargo run --release -p loomcc-emu -- run game.sfc --frames 120 --ppm screen.ppm
```

It is a test tool, not a player: there is no sound output and no window.

**Emulated:** the 65816 with cycle counts and memory speeds, all PPU modes a
line at a time, sprites, windows, colour math, DMA and HDMA, H/V interrupts,
joypads, the multiplier and divider, SRAM, LoROM and HiROM, and the SPC700
with its timers (the DSP keeps its registers, but makes no sound).

**Reported as faults** (`run` fails with a non-zero status unless
`--allow-faults`): writes to ROM or where nothing is mapped,
`brk`, `cop`, `wdm` and `stp`, and running code outside ROM and RAM.

RAM starts out full of `$55`, because a console's does not start at zero.

`trace` takes the options of Loom's `loom-emulator trace`, for the benchmarks
in `testbed/`.

## Accuracy

The two processors pass every case of the
[SingleStepTests](https://github.com/SingleStepTests) vectors: 5,080,400 for
the 65816 (registers, memory and cycle counts) and 256,000 for the SPC700. A
sample is checked by `cargo test`; for all of them, clone both repositories
into one folder and set `SINGLE_STEP_TESTS` to it.

Over the benchmarks whose code is the same as in `docs/RESULTS.md`, master
clock counts agree with MesenCore's to within 60 in 9,000 to 100,000.

Not emulated: mid-line register changes, hires at its full 512 pixels,
interlace, expansion chips, open bus.
