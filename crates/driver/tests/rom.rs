//! `-o game.sfc`: a ROM from C and assembly, with a small stand-in for
//! PVSnesLib's sources.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("loomcc-rom-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["lib/pvsneslib/source", "lib/pvsneslib/include", "lib/devkitsnes/include"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let source = dir.join("lib/pvsneslib/source");
    let start = ".include \"hdr.asm\"\n.bank 0\n.section \"start\" semifree\ntcc__start: rep #$30\n jsr.l main\n- bra -\n.ends\n\
                 .section \"empty\" superfree\nEmptyHandler: rti\nVBlank: rti\n.ends\n";
    let rest = ".include \"hdr.asm\"\n.section \"library\" superfree\nwait_here: rtl\n.ends\n.section \"left out\" superfree\nnot_used: rtl\n.ends\n";
    let map = ".memorymap\nslotsize $8000\ndefaultslot 0\nslot 0 $8000\nslot 1 0 $2000\nslot 2 $2000 $e000\n.endme\n.rombanksize $8000\n.rombanks 1\n";
    for (file, text) in [
        ("hdr.asm", map),
        ("crt0_snes.asm", start),
        ("libc.asm", rest),
        ("libm.asm", map),
        ("libtcc.asm", map),
        ("libc_c.c", "int helper(int x) { return x + 1; }\n"),
    ] {
        std::fs::write(source.join(file), text).unwrap();
    }
    dir
}

fn loomcc(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_loomcc")).current_dir(dir).env("PVSNESLIB_HOME", dir.join("lib")).args(args).output().unwrap()
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn a_rom_with_its_header() {
    let dir = folder("header");
    std::fs::write(
        dir.join("a.c"),
        "extern const unsigned char art[];\nvoid wait_here(void);\nint seen;\nint main(void) { seen = art[1]; wait_here(); return 0; }\n",
    )
    .unwrap();
    std::fs::write(dir.join("art.asm"), ".include \"hdr.asm\"\n.section \"art\" superfree\nart: .db 1, 2, 3\n.ends\n").unwrap();
    let out = loomcc(&dir, &["a.c", "art.asm", "--title=Two Words", "--listing=game.txt", "-o", "game.sfc"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(std::fs::read_to_string(dir.join("game.txt")).unwrap().contains("main:"));
    let rom = std::fs::read(dir.join("game.sfc")).unwrap();
    assert!(rom.len().is_power_of_two() && rom.len() >= 0x8000);
    assert_eq!(&rom[0x7fc0..0x7fd5], b"Two Words            ");
    let word = |at: usize| u16::from_le_bytes([rom[at], rom[at + 1]]);
    assert_eq!(word(0x7fdc) ^ word(0x7fde), 0xffff);
    assert_eq!(word(0x7fde), rom.iter().fold(0u16, |a, b| a.wrapping_add(*b as u16)));
    let symbols = std::fs::read_to_string(dir.join("game.sym")).unwrap();
    assert!(symbols.contains(" art\n") && symbols.contains(" wait_here\n") && !symbols.contains("not_used"), "{symbols}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_is_missing_is_named() {
    let dir = folder("missing");
    std::fs::write(dir.join("a.c"), "int absent(int);\nint main(void) { return absent(1); }\n").unwrap();
    let out = loomcc(&dir, &["a.c", "-o", "game.sfc"]);
    assert!(!out.status.success() && text(&out).contains("'absent' is not defined anywhere (used in 'main')"), "{}", text(&out));
    assert!(!dir.join("game.sfc").exists());
    std::fs::remove_dir_all(dir.join("lib/pvsneslib/source")).unwrap();
    assert!(text(&loomcc(&dir, &["a.c", "-o", "game.sfc"])).contains("PVSnesLib"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_header_of_ones_own_needs_vectors() {
    let dir = folder("vectors");
    std::fs::write(dir.join("a.c"), "int main(void) { return 0; }\n").unwrap();
    std::fs::copy(dir.join("lib/pvsneslib/source/hdr.asm"), dir.join("hdr.asm")).unwrap();
    let out = loomcc(&dir, &["a.c", "-o", "game.sfc"]);
    assert!(!out.status.success() && text(&out).contains("no reset vector"), "{}", text(&out));
    assert!(!dir.join("game.sfc").exists());
    let out = loomcc(&dir, &["a.c", "--generated-header", "-o", "game.sfc"]);
    assert!(out.status.success(), "{}", text(&out));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The library's variables are within reach of a short address, unless the
/// program has something else by that name.
#[test]
fn the_librarys_variables_are_near() {
    let dir = folder("near");
    std::fs::write(dir.join("a.c"), "extern unsigned mapwidth, somewhere;\nint main(void) { return mapwidth + somewhere; }\n").unwrap();
    std::fs::write(dir.join("own.asm"), ".section \"own\" superfree\nmapwidth: .dw 7\n.ends\n").unwrap();
    let asm = |args: &[&str]| {
        let out = loomcc(&dir, &[&["--whole-program", "-S", "-O2", "a.c", "-o", "a.s"], args].concat());
        assert!(out.status.success(), "{}", text(&out));
        std::fs::read_to_string(dir.join("a.s")).unwrap()
    };
    let near = asm(&[]);
    assert!(near.contains("lda.w mapwidth") && !near.contains(".w somewhere"), "{near}");
    assert!(!asm(&["--asm=own.asm"]).contains(".w mapwidth"));
    std::fs::remove_dir_all(&dir).unwrap();
}
