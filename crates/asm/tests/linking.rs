//! Several files: what stays, where it goes, and what is a mistake.

use loomcc_asm::link::Options;
use loomcc_asm::{link, Assembler, Files, Object, Rom};
use std::collections::HashMap;

struct Texts(HashMap<&'static str, &'static str>);

impl Files for Texts {
    fn read(&self, name: &str, _: &str) -> Result<(String, Vec<u8>), String> {
        self.0.get(name).map(|t| (name.to_string(), t.as_bytes().to_vec())).ok_or(format!("no file {name}"))
    }
}

/// Two banks, variables at $0000 of bank 0 and $2000 of bank $7E.
const HEADER: &str = "
.memorymap
slotsize $8000
defaultslot 0
slot 0 $8000
slot 1 $0 $2000
slot 2 $2000 $e000
.endme
.rombanksize $8000
.rombanks 2
";

fn objects(texts: &[&'static str]) -> Vec<Object> {
    let files = Texts(HashMap::from([("hdr.asm", HEADER)]));
    let one = |(k, t): (usize, &&str)| {
        let text = format!(".include \"hdr.asm\"\n.16bit\n{t}\n");
        Assembler::new(&files).assemble(&format!("{k}.asm"), text.as_bytes()).unwrap_or_else(|e| panic!("{}", e[0]))
    };
    texts.iter().enumerate().map(one).collect()
}

fn linked(texts: &[&'static str], options: Options) -> Result<Rom, String> {
    link(&objects(texts), &options).map_err(|e| e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))
}

fn address(rom: &Rom, name: &str) -> Option<u32> {
    rom.symbols.iter().find(|s| s.1 == name).map(|s| s.0)
}

const START: &str = ".bank 0\n.section \"start\" force\nstart: jsr.l used\n.ends";

#[test]
fn only_what_is_used_stays() {
    let texts = [START, ".section \"u\" superfree\nused: rtl\n.ends\n.section \"n\" superfree\nunused: rtl\n.ends"];
    let rom = linked(&texts, Options::default()).unwrap();
    let used = address(&rom, "used").unwrap();
    assert_eq!(address(&rom, "unused"), None);
    assert_eq!(rom.bytes[0], 0x22);
    assert_eq!(rom.bytes[1..4], used.to_le_bytes()[..3]);
    assert_eq!(rom.bytes[(used >> 16) as usize * 0x8000 + (used & 0x7fff) as usize], 0x6b);
    let all = linked(&texts, Options { keep_all: true, ..Options::default() }).unwrap();
    assert!(address(&all, "unused").is_some());
}

#[test]
fn a_rom_grows_as_far_as_it_may() {
    let texts = [
        START,
        ".section \"u\" superfree\nused: .dl a, b, c\n.ends",
        ".section \"a\" superfree\na: .dsb $7000, 1\n.ends\n.section \"b\" superfree\nb: .dsb $7000, 2\n.ends\n.section \"c\" superfree\nc: .dsb $7000, 3\n.ends",
    ];
    let e = linked(&texts, Options::default()).unwrap_err();
    assert!(e.contains("'c'") || e.contains("room"), "{e}");
    let rom = linked(&texts, Options { grow: Some(64), ..Options::default() }).unwrap();
    assert_eq!(rom.bytes.len(), 4 * 0x8000);
    let banks: std::collections::HashSet<_> = ["a", "b", "c"].map(|n| address(&rom, n).unwrap() >> 16).into();
    assert_eq!(banks.len(), 3);
}

#[test]
fn variables_do_not_share_an_address() {
    let texts = [
        START,
        ".section \"u\" superfree\nused: lda.w one\n sta.w two\n sta.w three\n rtl\n.ends",
        ".ramsection \"r1\" bank $7e slot 2\none dw\n.ends\n.ramsection \"r2\" bank $7e slot 2\ntwo dsb 6\nthree db\n.ends",
    ];
    let rom = linked(&texts, Options::default()).unwrap();
    let [one, two, three] = ["one", "two", "three"].map(|n| address(&rom, n).unwrap());
    assert_eq!(three, two + 6);
    assert!(one >= 0x7e2000 && two >= 0x7e2000);
    assert!(one + 2 <= two || one > three, "{one:x} {two:x}");
}

#[test]
fn a_name_in_two_files() {
    let twice = [START, ".section \"u\" superfree\nused: rtl\n.ends", ".section \"v\" superfree\nused: nop\n rtl\n.ends"];
    let e = linked(&twice, Options::default()).unwrap_err();
    assert!(e.contains("'used'"), "{e}");
    // A library gives way.
    let rom = linked(&twice, Options { library: 1, ..Options::default() }).unwrap();
    let at = address(&rom, "used").unwrap();
    assert_eq!(rom.bytes[(at >> 16) as usize * 0x8000 + (at & 0x7fff) as usize], 0x6b);
}

#[test]
fn a_missing_name_is_said_once() {
    let e = linked(&[".bank 0\n.section \"start\" force\nstart: jsr.l used\n jsr.l used\n jsr.l other\n.ends"], Options::default()).unwrap_err();
    assert_eq!(e.lines().count(), 2, "{e}");
    assert!(e.contains("'used' is not defined anywhere") && e.contains("0.asm:5"), "{e}");
}

#[test]
fn private_names_stay_in_their_file() {
    let rom = linked(
        &[START, ".section \"u\" superfree\nused: jsr.l used2\n_x: bra _x\n.ends", ".section \"v\" superfree\nused2: nop\n_x: bra _x\n.ends"],
        Options::default(),
    )
    .unwrap();
    assert!(address(&rom, "used2").is_some());
}

#[test]
fn a_branch_too_far_is_an_error() {
    let e = linked(&[".bank 0\n.section \"start\" force\nstart: bra end\n.dsb 200, 0\nend: rtl\n.ends"], Options::default()).unwrap_err();
    assert!(e.contains("0.asm:5"), "{e}");
}

/// PVSnesLib 4.6.0 writes `lda name.b` for variables in bank $7E.
#[test]
fn a_byte_for_a_variable_out_of_its_reach_is_a_word() {
    let texts = [".ramsection \"far\" bank $7e slot 2\nfar dw\n.ends\n.ramsection \"near\" bank 0 slot 1\nnear dw\n.ends\n\
                  .bank 0\n.org 0\n.section \"start\" force\nstart: lda far.b\nlda near.b\nrtl\n.ends"];
    let rom = linked(&texts, Options { keep_all: true, ..Options::default() }).unwrap();
    assert_eq!(rom.bytes[..6], [0xad, 0x00, 0x20, 0xa5, 0x00, 0x6b]);
}

#[test]
fn sections_start_at_the_origin() {
    // As wlalink places them.
    let text = ".bank 0\n.org $1234\n.section \"a\" force\na: .db 1,2,3\n.ends\n.section \"b\" force\nb: .db 4\n.ends\n\
        .org $300\n.section \"c\" semifree\nc: .db 5\n.ends\n.section \"d\" free\nd: .db 6\n.ends\n.section \"e\" force\ne: .db 7\n.ends\n\
        .section \"f\" force org $10\nf: .db 7\n.ends\n.org $500\n.db 9\n.section \"g\" force\ng: .db 8\n.ends\n\
        .orga $8600\n.section \"h\" force\nh: .db 8\n.ends";
    let rom = linked(&[text], Options { keep_all: true, ..Options::default() }).unwrap();
    // (`d` may be anywhere.)
    let at = ["a", "b", "c", "e", "f", "g", "h"].map(|n| address(&rom, n).unwrap());
    assert_eq!(at, [0x9234, 0x9237, 0x8300, 0x8302, 0x8010, 0x8501, 0x8600]);
}
