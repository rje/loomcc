//! `--standalone`: ROMs with loomcc's own library, run in crates/emu.

use loomcc_emu::Snes;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Compiles a file of the repository without PVSnesLib; the ROM and its symbols.
fn build(name: &str, file: &str, options: &[&str]) -> (Snes, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let rom: PathBuf = std::env::temp_dir().join(format!("loomcc-own-{name}-{}.sfc", std::process::id()));
    let mut c = Command::new(env!("CARGO_BIN_EXE_loomcc"));
    let o = c.env_remove("PVSNESLIB_HOME").args(["--standalone", "-Werror"]).args(options).arg(root.join(file)).arg("-o").arg(&rom).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let symbols = std::fs::read_to_string(rom.with_extension("sym")).unwrap();
    let snes = Snes::new(std::fs::read(&rom).unwrap(), 0x55).unwrap();
    std::fs::remove_file(rom.with_extension("sym")).unwrap();
    std::fs::remove_file(rom).unwrap();
    (snes, symbols)
}

fn address(symbols: &str, name: &str) -> u32 {
    let line = symbols.lines().find(|l| l.split(' ').nth(1) == Some(name)).unwrap_or_else(|| panic!("no {name}"));
    u32::from_str_radix(&line.split(' ').next().unwrap().replace(':', ""), 16).unwrap()
}

#[test]
fn the_library_works() {
    for (n, options) in [&["-O2"][..], &["-O0"], &["-Os"], &["-H"], &["--slowrom"], &["-H", "--slowrom"]].into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("runtime{n}"), "tests/standalone/runtime.c", options);
        let (done, wrong) = (address(&symbols, "done"), address(&symbols, "wrong"));
        for frame in 0..3000 {
            s.pads[0] = if (800..830).contains(&frame) { 0x1000 } else { 0 };
            s.run_frame();
            if s.peek16(done) == 0x600d || !s.faults.is_empty() {
                break;
            }
        }
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
        assert_eq!(s.peek16(done), 0x600d, "{options:?}: it does not end");
        assert_eq!((s.peek16(wrong), s.peek16(wrong + 2)), (0, 0), "{options:?}: the checks that failed, a bit for each");
    }
}

#[test]
fn text_is_on_the_screen() {
    let (mut s, _) = build("hello", "examples/hello/hello.c", &[]);
    (0..60).for_each(|_| s.run_frame());
    // The map is at $0400; characters are numbered from the space.
    let row = |y: usize| (0..32).map(|x| (s.ppu.vram[0x400 + 32 * y + x] as u8 + b' ') as char).collect::<String>();
    assert_eq!(row(0).trim_end(), "Hello from C on the SNES!");
    assert!(row(8).starts_with("frame    5"), "{}", row(8));
    assert!(s.faults.is_empty());
}

#[test]
fn pictures_are_on_the_screen() {
    let (mut s, _) = build("picture", "examples/picture/picture.c", &[]);
    s.draw = true;
    let rgb = |r: u16, g: u16, b: u16| r >> 3 | (g >> 3) << 5 | (b >> 3) << 10;
    let mut at = |frames: usize, pad: u16, x: usize, y: usize| {
        s.pads[0] = pad;
        (0..frames).for_each(|_| s.run_frame());
        assert!(s.faults.is_empty(), "{}", s.faults[0].what);
        s.ppu.frame[y * loomcc_emu::ppu::WIDTH + x] & 0x7fff
    };
    // As examples/picture/night.png and bird.png have them: the moon, the ground, the bird.
    assert_eq!(at(20, 0, 210, 40), rgb(248, 240, 200));
    assert_eq!(at(0, 0, 10, 220), rgb(16, 40, 40));
    assert_eq!(at(0, 0, 48, 105), rgb(248, 200, 64));
    // It flies to the right.
    assert_eq!(at(30, 0x0100, 78, 105), rgb(248, 200, 64));
}

const BUILDS: [&[&str]; 6] = [&["-O2"], &["-O0"], &["-Os"], &["-H"], &["--slowrom"], &["-O0", "-H", "--slowrom"]];

#[test]
fn functions_run_at_lines_of_the_screen() {
    for (n, options) in BUILDS.into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("lines{n}"), "tests/standalone/lines.c", options);
        s.draw = true;
        let of = |name| address(&symbols, name);
        (0..60).for_each(|_| s.run_frame());
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
        let row = |y: usize| s.ppu.frame[y * loomcc_emu::ppu::WIDTH] & 0x7fff;
        let rows: Vec<u16> = [0, 39, 40, 99, 100, 179, 180, 223].map(row).to_vec();
        assert_eq!(rows, [0, 0, 31, 31, 31 << 5, 31 << 5, 31 << 10, 31 << 10], "{options:?}");
        assert_eq!(s.peek16(of("wrong")), 0, "{options:?}: the program under it goes wrong");
        assert!(s.peek16(of("rounds")) > 20 && s.peek16(of("calls")) > 50, "{options:?}");
    }
}

#[test]
fn they_run_while_the_beam_is_out_of_the_picture() {
    for (n, options) in BUILDS.into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("beam{n}"), "tests/standalone/beam.c", options);
        let calls = address(&symbols, "calls");
        for _ in 0..900 {
            s.run_frame();
            if s.peek16(calls) & 0x8000 != 0 {
                break;
            }
        }
        assert!(s.peek16(calls) > 0x8000 + 20, "{options:?}");
        let [first, last, done] = ["first", "last", "done"].map(|n| s.peek16(address(&symbols, n)));
        // The picture ends at dot 274, and the next line of it starts at 340 + 22.
        assert!(first >= 274 && last < 310 && done < 362, "{options:?}: {first} to {last}, written at {done}");
    }
}
