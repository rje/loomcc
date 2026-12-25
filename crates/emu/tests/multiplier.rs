//! Results of the CPU's multiplier and divider, read in time and too early.

use loomcc_emu::Snes;

/// Runs `code` at $8000 for a frame; the faults and the word at $10.
fn run(code: &[u8]) -> (Vec<String>, u16) {
    let mut rom = vec![0u8; 0x8000];
    rom[..code.len()].copy_from_slice(code);
    rom[0x7fd5] = 0x20;
    rom[0x7ffc..0x7ffe].copy_from_slice(&[0x00, 0x80]);
    let mut s = Snes::new(rom, 0x55).unwrap();
    s.run_frame();
    (s.faults.iter().map(|f| f.what.clone()).collect(), u16::from_le_bytes([s.wram[0x10], s.wram[0x11]]))
}

/// clc; xce; rep #$20; `start`; `nops`; lda `result`; sta $10; bra *
fn program(start: &[u8], nops: usize, result: u8) -> Vec<u8> {
    let mut p = vec![0x18, 0xfb, 0xc2, 0x20];
    p.extend(start);
    p.extend(std::iter::repeat_n(0xea, nops));
    p.extend([0xad, result, 0x42, 0x85, 0x10, 0x80, 0xfe]);
    p
}

#[test]
fn multiplication() {
    // lda #$0c22; sta $4202: 34 * 12
    let start = [0xa9, 0x22, 0x0c, 0x8d, 0x02, 0x42];
    assert_eq!(run(&program(&start, 4, 0x16)), (vec![], 408));
    let (faults, _) = run(&program(&start, 0, 0x16));
    assert!(faults.iter().any(|f| f == "reads $4216 before the multiplication is done"), "{faults:?}");
}

#[test]
fn division() {
    // lda #1000; sta $4204; sep #$20; lda #7; sta $4206; rep #$20
    let start = [0xa9, 0xe8, 0x03, 0x8d, 0x04, 0x42, 0xe2, 0x20, 0xa9, 0x07, 0x8d, 0x06, 0x42, 0xc2, 0x20];
    assert_eq!(run(&program(&start, 8, 0x14)), (vec![], 142));
    assert_eq!(run(&program(&start, 8, 0x16)), (vec![], 6));
    let (faults, _) = run(&program(&start, 2, 0x14));
    assert!(faults.iter().any(|f| f == "reads $4214 before the division is done"), "{faults:?}");
}
