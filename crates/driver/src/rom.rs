//! From assembly to a ROM: `loomcc -o game.sfc`.
//!
//! The library is PVSnesLib, from its sources, or loomcc's own small one
//! (`--standalone`): its assembly is assembled with the program's, and its C
//! part (printf, malloc) is compiled with the program's C.

use crate::args::Args;
use loomcc_asm::link::Options;
use loomcc_asm::{link, Assembler, Files, Object, Rom};
use std::path::{Path, PathBuf};

pub enum Library {
    /// Where its files are.
    PvsnesLib {
        source: PathBuf,
        include: [PathBuf; 2],
    },
    Own,
}

const LIBRARY: [&str; 4] = ["crt0_snes.asm", "libc.asm", "libm.asm", "libtcc.asm"];
const LIBRARY_C: &str = "libc_c.c";

/// loomcc's own library: start-up code, and C files. (What a program does not
/// use of them is left out.)
pub const START: &str = include_str!("../runtime/start.asm");
const OWN_C: &[(&str, &str)] = &[
    ("snesio.c", include_str!("../runtime/snesio.c")),
    ("string.c", include_str!("../runtime/string.c")),
    ("stdlib.c", include_str!("../runtime/stdlib.c")),
    ("stdio.c", include_str!("../runtime/stdio.c")),
    ("console.c", include_str!("../runtime/console.c")),
    ("sound.c", include_str!("../runtime/sound.c")),
];

pub fn add_own_library(pp: &mut loomcc_pp::Options) {
    pp.virtual_files.insert(Path::new(crate::BUILTIN_DIR).join(crate::FORMAT.0), crate::FORMAT.1);
    pp.virtual_files.extend(OWN_C.iter().map(|(n, text)| (Path::new(crate::BUILTIN_DIR).join(n), *text)));
}

/// What a program says of itself in the ROM's header.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Header {
    pub title: Option<String>,
    pub slow: bool,
    /// KB of battery-backed RAM.
    pub sram: u32,
    pub pal: bool,
}

impl Library {
    pub fn find(args: &Args) -> Result<Library, String> {
        if args.standalone {
            return Ok(Library::Own);
        }
        let home = match &args.pvsneslib {
            Some(d) => d.clone(),
            None => {
                let h = std::env::var("PVSNESLIB_HOME").ok().filter(|h| !h.is_empty());
                home(&h.ok_or("a ROM needs PVSnesLib: set PVSNESLIB_HOME to its folder, or give --pvsneslib=DIR; or make one without it: --standalone")?)
            }
        };
        let source = home.join("pvsneslib/source");
        match source.join(LIBRARY[0]).is_file() {
            true => Ok(Library::PvsnesLib { source, include: [home.join("pvsneslib/include"), home.join("devkitsnes/include")] }),
            // Its release packages hold the library as objects of WLA-DX.
            false if home.join("pvsneslib/lib").is_dir() => Err(format!(
                "{} has no pvsneslib/source: loomcc makes the library from its sources, which PVSnesLib's packages leave out; \
                 use a clone of its repository (it need not be built)",
                home.display()
            )),
            false => Err(format!("{} has no pvsneslib/source/{}: is this PVSnesLib's folder?", home.display(), LIBRARY[0])),
        }
    }

    pub fn include_dirs(&self) -> Vec<PathBuf> {
        match self {
            Library::PvsnesLib { include, .. } => include.to_vec(),
            Library::Own => vec![],
        }
    }

    /// Its assembly files; loomcc's own is `START`.
    pub fn assembly(&self) -> Vec<PathBuf> {
        match self {
            Library::PvsnesLib { source, .. } => LIBRARY.iter().map(|f| source.join(f)).collect(),
            Library::Own => vec![],
        }
    }

    pub fn c(&self) -> Vec<PathBuf> {
        match self {
            Library::PvsnesLib { source, .. } => vec![source.join(LIBRARY_C)],
            Library::Own => OWN_C.iter().map(|(n, _)| Path::new(crate::BUILTIN_DIR).join(n)).collect(),
        }
    }
}

/// Has the PVSnesLib in use these names, in one of its sources or as built?
pub fn library_has(args: &Args, source: &str, names: &[&str]) -> bool {
    let set = || std::env::var("PVSNESLIB_HOME").ok().filter(|h| !h.is_empty()).map(|h| home(&h));
    let Some(at) = args.pvsneslib.clone().or_else(set) else { return false };
    let source = format!("pvsneslib/source/{source}.asm");
    let files = [&source, "pvsneslib/lib/LoROM_FastROM/libc.obj", "pvsneslib/lib/LoROM_SlowROM/libc.obj"];
    let Some(text) = files.iter().find_map(|f| std::fs::read(at.join(f)).ok()) else { return false };
    names.iter().all(|n| text.windows(n.len()).any(|w| w == n.as_bytes()))
}

/// PVSnesLib's guide has Windows users write `/c/snesdev`.
fn home(text: &str) -> PathBuf {
    let b = text.as_bytes();
    if cfg!(windows) && b.len() > 1 && b[0] == b'/' && b[1].is_ascii_alphabetic() && (b.len() == 2 || b[2] == b'/') {
        return PathBuf::from(format!("{}:{}/", b[1] as char, &text[2..]));
    }
    PathBuf::from(text)
}

/// Files that are made up here, and those in some folders.
struct Sources<'a> {
    made: &'a [(&'a str, String)],
    dirs: Vec<&'a Path>,
}

impl Files for Sources<'_> {
    fn read(&self, name: &str, from: &str) -> Result<(String, Vec<u8>), String> {
        if let Some((n, text)) = self.made.iter().find(|m| m.0 == name) {
            return Ok((n.to_string(), text.clone().into_bytes()));
        }
        let name = name.replace('\\', "/");
        let beside = Path::new(from).parent().map(|p| p.join(&name));
        let p = self.dirs.iter().map(|d| d.join(&name)).chain(beside).find(|p| p.is_file()).ok_or_else(|| format!("cannot find {name}"))?;
        std::fs::read(&p).map(|b| (p.to_string_lossy().into_owned(), b)).map_err(|e| format!("{}: {e}", p.display()))
    }
}

/// The memory map, header and vectors, as PVSnesLib's makefiles write them.
fn header(args: &Args, name: &str) -> String {
    let h = &args.header;
    let title: String = h.title.clone().unwrap_or_else(|| name.to_uppercase());
    let title: String = title.chars().map(|c| if (' '..='~').contains(&c) && c != '"' && c != '\\' && c != '{' { c } else { ' ' }).take(21).collect();
    let (size, slot, base) = if args.hirom { (0x10000, 0, if h.slow { 0x40 } else { 0xc0 }) } else { (0x8000, 0x8000, if h.slow { 0 } else { 0x80 }) };
    let define = |on: bool, name: &str| if on { format!(".define {name} 1\n") } else { String::new() };
    format!(
        "{}{}.memorymap
slotsize {size}
defaultslot 0
slot 0 {slot}
slot 1 0 $2000
slot 2 $2000 $e000
slot 3 0 $10000
slot 4 $6000 $2000
.endme
.rombanksize {size}
.rombanks 1
.snesheader
id \"SNES\"
name \"{title}\"
{}
{}
cartridgetype {}
romsize 7
sramsize {}
country {}
licenseecode 0
version 0
.endsnes
.snesnativevector
cop EmptyHandler
brk EmptyHandler
abort EmptyHandler
nmi VBlank
irq {}
.endnativevector
.snesemuvector
cop EmptyHandler
abort EmptyHandler
nmi EmptyHandler
reset tcc__start
irqbrk EmptyHandler
.endemuvector
.base {base}
",
        define(args.hirom, "HIROM"),
        define(!h.slow, "FASTROM"),
        if h.slow { "slowrom" } else { "fastrom" },
        if args.hirom { "hirom" } else { "lorom" },
        if h.sram > 0 { 2 } else { 0 },
        if h.sram > 0 { h.sram.next_power_of_two().ilog2() } else { 0 },
        if h.pal { 2 } else { 1 },
        if args.standalone { "LineHandler" } else { "EmptyHandler" },
    )
}

/// Links the program's assembly (`text`, from its C files, called `name`) with
/// its hand-written files and the library.
pub fn build(args: &Args, library: &Library, name: &str, text: &str) -> Result<Rom, String> {
    let mut errors: Vec<String> = vec![];
    let mut objects: Vec<Object> = vec![];
    let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let mut assemble = |files: &Sources, path: &str, text: &[u8]| {
        let mut asm = Assembler::new(files);
        // (Names of static things in PVSnesLib's C have it in them.)
        asm.name(path);
        match asm.assemble(path, text) {
            Ok(o) => objects.push(o),
            Err(e) => errors.extend(e.iter().map(|e| e.to_string())),
        }
    };
    // A project may have a header of its own; the size is ours only without.
    let own_header = Path::new("hdr.asm").is_file() && !args.ignore_header;
    let made = [("hdr.asm", header(args, name))];
    let mut dirs = vec![Path::new("")];
    dirs.extend(args.pp.include_dirs.iter().map(|d| d.as_path()));
    let own = Sources { made: if own_header { &[] } else { &made }, dirs };
    assemble(&own, &format!("{name}.asm"), &loomcc_pp::source_bytes(text));
    for f in &args.asm {
        assemble(&own, &f.to_string_lossy(), &read(f)?);
    }
    let own_objects = args.asm.len() + 1;
    if matches!(library, Library::Own) {
        let fill = [
            ("{FIRST}", if args.hirom { ".ORG $8000" } else { "" }),
            ("{BASE}", if args.hirom { "$C0" } else { "$80" }),
            ("{FAST}", if args.header.slow { "0" } else { "1" }),
            ("{ENTRY}", &args.entry),
        ];
        let text = fill.iter().fold(START.to_string(), |t, (name, value)| t.replace(name, value));
        assemble(&Sources { made: &made, dirs: vec![] }, "start.asm", text.as_bytes());
    }
    let speed = |on: bool, text: &str| if on { text.to_string() } else { String::new() };
    let config = speed(args.hirom, ".define HIROM 1\n") + if args.header.slow { ".slowrom\n" } else { ".fastrom\n.define FASTROM 1\n" };
    let made = [("comp_defs.asm", config), ("libc_c.asm", String::new())];
    for f in library.assembly() {
        assemble(&Sources { made: &made, dirs: f.parent().into_iter().collect() }, &f.to_string_lossy(), &read(&f)?);
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let most = if args.hirom { 0x40 } else { 0x80 };
    let options = Options { grow: (!own_header).then_some(most), library: objects.len() - own_objects, ..Options::default() };
    // The compiler's assembly is in no file: name the function instead.
    let compiled = format!("{name}.asm");
    let say = |e: &loomcc_asm::Error| match (&e.section, &e.at) {
        (Some(s), Some(at)) if *at.file == *compiled => format!("error: {} (used in '{}')", e.text, loomcc_w65816::c_name(s.strip_prefix("lcc.").unwrap_or(s))),
        _ => e.to_string(),
    };
    let rom = link(&objects, &options).map_err(|e| e.iter().map(say).collect::<Vec<_>>().join("\n"))?;
    // Without a start nothing is used, and all is left out.
    let reset = if args.hirom { 0xfffc } else { 0x7ffc };
    if own_header && rom.bytes.get(reset..reset + 2) == Some(&[0, 0]) {
        return Err("the hdr.asm in this folder has no reset vector (.snesemuvector); --generated-header does without it".into());
    }
    Ok(rom)
}
