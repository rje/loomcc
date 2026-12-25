//! `loomcc-asm`: assembles and links a ROM.

use loomcc_asm::link::Options;
use loomcc_asm::{link, Assembler, Error, Files, Object};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
loomcc-asm: assembles files in WLA-DX syntax and links them to a ROM

  loomcc-asm [options] FILE... -o ROM
      -C DIR        read the files that follow as if started in DIR
      -I DIR        look for included files here too
      -D NAME[=N]   define a name (1)
      --sym FILE    write the labels and their addresses
      --keep-all    also link sections that nothing refers to
      --like SYM    put sections where they are in this file, which wlalink
                    wrote with -S -A (to compare the ROMs)
";

pub struct Disk {
    pub root: PathBuf,
    pub dirs: Vec<PathBuf>,
}

impl Files for Disk {
    fn read(&self, name: &str, from: &str) -> Result<(String, Vec<u8>), String> {
        let name = name.replace('\\', "/");
        let beside = std::path::Path::new(from).parent().map(|p| p.join(&name));
        let tries = std::iter::once(self.root.join(&name)).chain(self.dirs.iter().map(|d| d.join(&name))).chain(beside);
        for p in tries {
            if p.is_file() {
                return std::fs::read(&p).map(|b| (p.to_string_lossy().into_owned(), b)).map_err(|e| format!("{}: {e}", p.display()));
            }
        }
        Err(format!("cannot find {name}"))
    }
}

/// Section starts from the symbols of a ROM that wlalink linked.
fn places(objects: &[Object], sym: &str) -> Vec<Option<u32>> {
    let mut starts: HashMap<&str, Vec<u32>> = HashMap::new(); // of labels too
    for l in sym.lines() {
        let Some((a, n)) = l.split_once(' ') else { continue };
        let Ok(a) = u32::from_str_radix(&a.replace(':', ""), 16) else { continue };
        starts.entry(n).or_default().push(a);
    }
    let sections = objects.iter().flat_map(|o| &o.sections);
    sections
        .map(|s| {
            let start = starts.get_mut(format!("SECTIONSTART_{}", s.name).as_str()).filter(|v| !v.is_empty()).map(|v| v.remove(0));
            // (There is no such name for a section appended to another.)
            let at = start.or_else(|| s.labels.iter().find_map(|(l, o)| Some(starts.get(loomcc_asm::expr::unhide(l).as_str())?.first()? - o)))?;
            Some(at - (s.base << 16))
        })
        .collect()
}

fn run() -> Result<(), Vec<Error>> {
    let mut args = std::env::args().skip(1);
    let (mut files, mut out, mut sym, mut like) = (vec![], None, None, None);
    let mut disk = Disk { root: PathBuf::new(), dirs: vec![] };
    let mut root = PathBuf::new();
    let mut defines = vec![];
    let mut options = Options::default();
    let plain = |text: String| vec![Error { at: None, text, section: None }];
    while let Some(a) = args.next() {
        let mut value = || args.next().ok_or(plain(format!("{a} needs a value")));
        match a.as_str() {
            "-o" => out = Some(value()?),
            "-C" => root = PathBuf::from(value()?),
            "-I" => disk.dirs.push(value()?.into()),
            "-D" => {
                let v = value()?;
                let (n, v) = v.split_once('=').unwrap_or((&v, "1"));
                defines.push((n.to_string(), v.parse().map_err(|_| plain(format!("{v} is not a number")))?));
            }
            "--sym" => sym = Some(value()?),
            "--like" => like = Some(value()?),
            "--keep-all" => options.keep_all = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            _ if a.starts_with('-') => return Err(plain(format!("{a} is not known; see --help"))),
            _ => files.push((root.clone(), a)),
        }
    }
    let out = out.filter(|_| !files.is_empty()).ok_or(plain("give files and -o ROM; see --help".into()))?;
    let read = |f: &str| std::fs::read(f).map_err(|e| plain(format!("{f}: {e}")));
    let mut objects = vec![];
    let mut errors = vec![];
    for (root, f) in &files {
        disk.root.clone_from(root);
        let mut asm = Assembler::new(&disk);
        asm.name(f);
        let f = &root.join(f).to_string_lossy().into_owned();
        for (n, v) in &defines {
            asm.define(n, *v);
        }
        match asm.assemble(f, &read(f)?) {
            Ok(o) => objects.push(o),
            Err(e) => errors.extend(e),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    if let Some(l) = like {
        options.places = Some(places(&objects, &String::from_utf8_lossy(&read(&l)?)));
    }
    let rom = link(&objects, &options)?;
    let write = |f: &str, b: &[u8]| std::fs::write(f, b).map_err(|e| plain(format!("{f}: {e}")));
    write(&out, &rom.bytes)?;
    if let Some(s) = sym {
        write(&s, rom.symbol_file().as_bytes())?;
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            for e in errors {
                eprintln!("{e}");
            }
            ExitCode::FAILURE
        }
    }
}
