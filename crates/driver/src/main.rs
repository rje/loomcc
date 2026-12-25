//! loomcc: the command-line driver.

use loomcc::args::{self, Args, Command, Mode};
use loomcc::{rom, Request};
use loomcc_pp::{Level, Preprocessor};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    // Deeply nested programs (thousands of case labels, long else-if
    // chains) recurse deeply in the parser and sema: give them room.
    let child = std::thread::Builder::new().stack_size(512 << 20).spawn(real_main).expect("spawn compiler thread");
    child.join().unwrap_or(ExitCode::from(101))
}

fn real_main() -> ExitCode {
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(Command::Compile(a)) => a,
        Ok(Command::Help) => {
            print!("{}", args::USAGE);
            return ExitCode::SUCCESS;
        }
        Ok(Command::Version) => {
            println!("loomcc {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("loomcc: {e}");
            return ExitCode::from(2);
        }
    };
    let r = match args.mode {
        Mode::EmitIr | Mode::Assembly | Mode::Interpret | Mode::Rom => whole_program(&args),
        _ => each_file(&args),
    };
    match r {
        Ok(c) => c,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("loomcc: {e}");
            }
            ExitCode::from(1)
        }
    }
}

fn write_output(args: &Args, text: &str) -> Result<(), String> {
    match &args.output {
        Some(p) => std::fs::write(p, loomcc_pp::source_bytes(text)).map_err(|e| format!("{}: {e}", p.display())),
        None => {
            use std::io::Write;
            // A closed pipe (`loomcc -S x.c | head`) is not an error.
            let _ = std::io::stdout().write_all(&loomcc_pp::source_bytes(text));
            Ok(())
        }
    }
}

/// Make rules: the output depends on every file read; each header is also a
/// target, so that deleting one does not stop make.
fn write_deps(args: &Args, included: &[PathBuf]) -> Result<(), String> {
    let Some(f) = &args.depfile else { return Ok(()) };
    let esc = |p: &Path| p.display().to_string().replace(' ', "\\ ");
    let target = args.output.clone().unwrap_or_else(|| args.inputs[0].with_extension("asm"));
    let mut seen = HashSet::new();
    let files: Vec<String> = included.iter().filter(|p| !loomcc::is_builtin_header(p) && seen.insert(p.as_path())).map(|p| esc(p)).collect();
    let mut t = format!("{}: {}\n", esc(&target), files.join(" \\\n  "));
    for h in included.iter().filter(|p| !args.inputs.contains(p)).map(|p| esc(p)).filter(|p| files.contains(p)).collect::<std::collections::BTreeSet<_>>() {
        t.push_str(&format!("{h}:\n"));
    }
    std::fs::write(f, t).map_err(|e| format!("{}: {e}", f.display()))
}

/// The C functions that hand assembly calls.
fn callback_targets(files: &[PathBuf]) -> Result<Option<HashSet<String>>, String> {
    if files.is_empty() {
        return Ok(None);
    }
    let mut out = HashSet::new();
    for f in files {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        for line in text.lines() {
            let mut parts = line.split(';').next().unwrap_or("").split_whitespace();
            if let (Some(op), Some(target)) = (parts.next(), parts.next()) {
                if matches!(op.to_ascii_lowercase().as_str(), "jsl" | "jsr.l" | "jml" | "jmp.l") {
                    out.insert(target.to_string());
                }
            }
        }
    }
    Ok(Some(out))
}

fn names_in(line: &str, names: &mut HashSet<String>) {
    names.extend(line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').filter(|w| w.starts_with(|c: char| !c.is_ascii_digit())).map(String::from));
}

/// Every name in the program's assembly files and the files they include.
/// Returns the files read, too.
fn assembly_names(files: &[PathBuf]) -> Result<(HashSet<String>, Vec<PathBuf>), String> {
    let mut names = HashSet::new();
    let mut read: Vec<PathBuf> = Vec::new();
    let mut work = files.to_vec();
    while let Some(f) = work.pop() {
        if read.contains(&f) {
            continue;
        }
        let bytes = std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        for line in String::from_utf8_lossy(&bytes).lines() {
            let line = line.split(';').next().unwrap_or("");
            names_in(line, &mut names);
            // wla-65816 looks for an included file from where it runs.
            if line.trim_start().to_ascii_lowercase().starts_with(".inc") {
                if let Some(name) = line.split('"').nth(1).filter(|n| !n.is_empty()) {
                    let near = f.parent().map(|d| d.join(name));
                    work.extend([Some(PathBuf::from(name)), near].into_iter().flatten().find(|p| p.is_file()));
                }
            }
        }
        read.push(f);
    }
    Ok((names, read))
}

/// The labels in assembly files: the first word of a line, more or less.
fn defined_in(files: &[PathBuf]) -> HashSet<String> {
    let texts = files.iter().filter_map(|f| std::fs::read(f).ok());
    texts
        .flat_map(|t| {
            let word = |l: &str| l.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').find(|w| !w.is_empty()).map(String::from);
            String::from_utf8_lossy(&t).lines().filter_map(word).collect::<Vec<_>>()
        })
        .collect()
}

/// The modes that lower all the files to one module.
fn whole_program(args: &Args) -> Result<ExitCode, String> {
    let stem = args.output.as_ref().or(args.inputs.first()).and_then(|p| p.file_stem());
    let tag = stem.map_or_else(|| "unit".into(), |s| s.to_string_lossy().to_string());
    // For a ROM, the library is part of the program.
    let library = if args.mode == Mode::Rom { Some(rom::Library::find(args)?) } else { None };
    let library_c: Vec<PathBuf> = library.iter().flat_map(|l| l.c()).collect();
    let mut pp = args.pp.clone();
    pp.system_dirs.extend(library.iter().flat_map(|l| l.include_dirs()));
    let mut assembly_read = Vec::new();
    let mut public = None;
    if args.whole_program {
        let library_files = library.iter().flat_map(|l| l.assembly());
        let (mut names, read) = assembly_names(&args.asm.iter().cloned().chain(library_files).collect::<Vec<_>>())?;
        names.extend(args.exports.iter().cloned());
        if matches!(library, Some(rom::Library::Own)) {
            names_in(rom::START, &mut names);
        }
        assembly_read = read;
        public = Some(names);
    }
    // The startup code's own call is no callback.
    let mut callbacks =
        match (&public.as_ref().map(|p| p.iter().filter(|n| **n != args.entry).cloned().collect::<HashSet<_>>()), callback_targets(&args.asm_callbacks)?) {
            (_, Some(named)) => loomcc_w65816::Callbacks::Named(named),
            (Some(names), None) => loomcc_w65816::Callbacks::Assembly(names.clone()),
            (None, None) => loomcc_w65816::Callbacks::Unknown,
        };
    if let Some(p) = &mut public {
        p.insert(args.entry.clone());
    }
    let in_assembly = defined_in(&args.asm);
    let own = args.builtin && !args.standalone;
    let replace = loomcc::Replace {
        sprites: own,
        text: own && rom::library_has(args, "textfont", &loomcc::TEXT_VARIABLES),
        random: own && rom::library_has(args, "consoles", &loomcc::RANDOM_VARIABLES),
    };
    let mut no_inline: HashSet<String> = HashSet::new();
    let compile = |no_inline: &HashSet<String>| {
        loomcc::compile_ir(&Request {
            paths: &args.inputs,
            library: &library_c,
            pp: &pp,
            prefix: &if matches!(args.mode, Mode::Assembly | Mode::Rom) { format!("{tag}_") } else { String::new() },
            opt_level: args.opt,
            small: args.small,
            no_inline_into: no_inline,
            public: public.as_ref(),
            quiet: args.quiet,
            places: args.places,
            replace,
            in_assembly: &in_assembly,
        })
    };
    let c = compile(&no_inline);
    eprint!("{}", c.messages);
    let mut warnings = c.warnings;
    let Some(mut m) = c.module.filter(|_| !c.failed) else { return Err(String::new()) };
    if let loomcc_w65816::Callbacks::Named(names) | loomcc_w65816::Callbacks::Assembly(names) = &mut callbacks {
        names.extend(m.asm_names().map(String::from));
    }
    let out = match args.mode {
        Mode::EmitIr => loomcc_ir::print_module(&m),
        Mode::Interpret => {
            let r = loomcc_ir::interp::Machine::new(&m).run_main("main");
            print!("{}", r.out);
            return match r.exit {
                Ok(code) => Ok(ExitCode::from((code & 0xff) as u8)),
                Err(e) => {
                    eprintln!("loomcc: interpreter: {e}");
                    Ok(ExitCode::from(125))
                }
            };
        }
        _ => {
            let opts = loomcc_w65816::Options {
                tag: tag.clone(),
                rom_base: if args.hirom { 0xc0 } else { 0x80 },
                callbacks: callbacks.clone(),
                stack_budget: args.stack_budget,
                entry: args.entry.clone(),
                copies: args.opt >= 2 && !args.small,
            };
            let mut o = loomcc_w65816::compile_module(&m, &opts);
            // A function larger than a ROM bank cannot link (F28): compile
            // again without inlining into it (inlining is what usually
            // makes it that big), until nothing overflows or the same
            // functions are still too big on their own.
            while o.oversized.iter().any(|(n, _)| !no_inline.contains(n)) {
                no_inline.extend(o.oversized.iter().map(|(n, _)| n.clone()));
                let c = compile(&no_inline);
                let Some(again) = c.module.filter(|_| !c.failed) else {
                    eprint!("{}", c.messages);
                    return Err(String::new());
                };
                m = again;
                o = loomcc_w65816::compile_module(&m, &opts);
            }
            // Still too big: the backend placed it in several sections
            // (or reported an error if a single stretch overflows).
            let split = o.oversized.iter().map(|(n, bytes)| {
                format!(
                    "function '{}' compiles to {} bytes of code, more than a {}-byte ROM bank, even without inlining into it; it is split across banks (jumps between the parts cost a little)",
                    loomcc_w65816::c_name(n),
                    bytes,
                    loomcc_w65816::BANK_BYTES
                )
            });
            for w in split.chain(o.warnings.iter().cloned()).filter(|_| !args.quiet.all) {
                eprintln!("loomcc: warning: {w}");
                warnings += 1;
            }
            for e in &o.errors {
                eprintln!("loomcc: error: {e}");
            }
            if !o.errors.is_empty() {
                return Err(String::new());
            }
            if let Some(f) = &args.report {
                std::fs::write(f, o.sizes.report(o.cstack_bytes)).map_err(|e| format!("{}: {e}", f.display()))?;
            }
            o.asm
        }
    };
    if args.warnings_are_errors && warnings > 0 {
        return Err("warnings are errors (-Werror)".into());
    }
    match &library {
        Some(l) => {
            if let Some(f) = &args.listing {
                std::fs::write(f, loomcc_pp::source_bytes(&out)).map_err(|e| format!("{}: {e}", f.display()))?;
            }
            let r = rom::build(args, l, &tag, &out)?;
            let f = args.output.as_ref().unwrap();
            let put = |f: &Path, bytes: &[u8]| std::fs::write(f, bytes).map_err(|e| format!("{}: {e}", f.display()));
            put(f, &r.bytes)?;
            let mut symbols = r.symbol_file();
            if args.places {
                let folder = f.parent().unwrap_or(Path::new(""));
                symbols += &source_lines(&r, &m.files, folder);
            }
            put(&f.with_extension("sym"), symbols.as_bytes())?;
        }
        None => write_output(args, &out)?,
    }
    write_deps(args, &c.included.into_iter().chain(assembly_read).collect::<Vec<_>>())?;
    Ok(ExitCode::SUCCESS)
}

/// Where each instruction comes from, for a debugger that shows the C.
fn source_lines(r: &loomcc_asm::Rom, files: &[String], folder: &Path) -> String {
    // (Those of loomcc's own library are in no folder.)
    let mut there = vec![];
    let mut number = HashMap::new();
    for (k, f) in files.iter().enumerate() {
        if let Ok(text) = std::fs::read(f) {
            number.insert(k, there.len());
            there.push((from_folder(Path::new(f), folder), loomcc_asm::crc32(&text)));
        }
    }
    let place = loomcc_w65816::place_of(files);
    r.line_file(&there, &|label| place(label).and_then(|(f, line)| Some((*number.get(&f)?, line))))
}

/// How to get to a file from a folder.
fn from_folder(file: &Path, folder: &Path) -> String {
    let here = std::env::current_dir().unwrap_or_default();
    let whole = |p: &Path| std::fs::canonicalize(here.join(p)).unwrap_or_else(|_| here.join(p));
    let (file, folder) = (whole(file), whole(folder));
    let same = file.components().zip(folder.components()).take_while(|(a, b)| a == b).count();
    if same == 0 {
        return file.to_string_lossy().replace('\\', "/");
    }
    let up = folder.components().skip(same).map(|_| "..".to_string());
    up.chain(file.components().skip(same).map(|c| c.as_os_str().to_string_lossy().to_string())).collect::<Vec<_>>().join("/")
}

/// The modes that work on one file at a time.
fn each_file(args: &Args) -> Result<ExitCode, String> {
    let mut out = String::new();
    let mut included = Vec::new();
    let mut failed = false;
    for input in &args.inputs {
        let mut pp = Preprocessor::new(args.pp.clone());
        let toks = match pp.run_file(input) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("loomcc: {e}");
                failed = true;
                continue;
            }
        };
        let mut report = |pp: &Preprocessor, diags: &[loomcc_pp::Diag]| {
            for d in loomcc::shown(diags, args.quiet) {
                eprintln!("{}", pp.sources.render(d));
                failed |= d.level == Level::Error || args.warnings_are_errors && d.level == Level::Warning;
            }
        };
        report(&pp, &pp.diags);
        included.extend(pp.included.iter().cloned());
        match args.mode {
            Mode::Preprocess => out.push_str(&loomcc_pp::print::print_tokens(&toks)),
            Mode::Tokens => {
                for t in toks.iter().filter(|t| !t.is_eof()) {
                    out.push_str(&t.text);
                    out.push('\n');
                }
            }
            _ if pp.has_errors() => {}
            _ => {
                let (unit, diags) = loomcc_parse::parse(&toks);
                report(&pp, &diags);
                if args.mode == Mode::PrintAst {
                    out.push_str(&loomcc_parse::print::print_unit(&unit));
                    continue;
                }
                let name = input.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let (_, diags) = loomcc_sema::check(&unit, &name, loomcc::layout(&args.pp));
                report(&pp, &diags);
            }
        }
    }
    write_output(args, &out)?;
    write_deps(args, &included)?;
    Ok(ExitCode::from(failed as u8))
}
