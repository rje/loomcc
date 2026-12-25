//! What each line of assembly becomes: see the comment in statements.txt.

use loomcc_asm::{link, Assembler, Files};

struct NoFiles;

impl Files for NoFiles {
    fn read(&self, name: &str, _: &str) -> Result<(String, Vec<u8>), String> {
        Err(format!("no file {name}"))
    }
}

fn bytes(line: &str, mode: &str) -> Result<Vec<u8>, String> {
    let text = format!(
        ".memorymap\nslotsize $8000\ndefaultslot 0\nslot 0 $8000\n.endme\n.rombanksize $8000\n.rombanks 2\n.bank 0\n\
         {mode}\n.section \"a\" force\n{}\nfar:\n.ends\n",
        line.replace(" | ", "\n")
    );
    let say = |e: Vec<loomcc_asm::Error>| e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n");
    let object = Assembler::new(&NoFiles).assemble("t.asm", text.as_bytes()).map_err(say)?;
    let rom = link(&[object], &Default::default()).map_err(say)?;
    let end = rom.symbols.iter().find(|s| s.1 == "far").expect("no label at the end").0 & 0x7fff;
    Ok(rom.bytes[..end as usize].to_vec())
}

#[test]
fn as_written_down() {
    let (mut mode, mut count) = ("", 0);
    for line in include_str!("statements.txt").lines() {
        if let Some(m) = line.strip_prefix("mode ") {
            mode = m;
        } else if let Some((statement, rest)) = line.split_once(" => ").filter(|_| !line.starts_with("##")) {
            let expected = rest.split("  (").next().unwrap().trim();
            let got = bytes(statement.trim_end(), mode);
            let hex = got.as_ref().map_or("error".to_string(), |b| b.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
            assert_eq!(hex, expected, "{statement} ({got:?})");
            count += 1;
        }
    }
    assert!(count > 300);
}
