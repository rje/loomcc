//! The command line.

use crate::rom::Header;
use loomcc_pp::{Define, Options};
use std::path::PathBuf;

pub const USAGE: &str = "\
loomcc: a whole-program C compiler for the SNES (65816)

usage: loomcc [options] file.c... [file.asm...] -o game.sfc
       loomcc MODE [options] file.c... [-o out]

Give all the C files of a program in one command, and for a ROM (.sfc or .smc)
its assembly files too. A ROM needs no other tool, only PVSnesLib's folder.

modes:
  -S                    compile the program to one WLA-DX assembly file
  -E                    preprocess
  -fsyntax-only         check for errors only
  --run-ir              compile and run main() in the built-in interpreter
  --emit-ir             print the intermediate representation
  --print-ast           parse and print back as C
  --tokens              print one preprocessing token a line

options:
  -o FILE               write the output to FILE (default: standard output)
  -I, -iquote, -isystem DIR    add a directory to search for headers
  -D NAME[=VALUE], -U NAME     define or undefine a macro
  -nostdinc             leave out loomcc's own standard headers
  -O0, -O1, -O2         optimisation level (default -O2; -O3 is the same)
  -Os                   smaller code, a little slower
  -fno-builtin          call PVSnesLib's oamSet, sprintf, ... instead of using
                        loomcc's own, which do the same in less time
  -std=STANDARD         accepted for c89 to c17; loomcc always compiles C17
  -g                    label the code with the C lines it comes from, for a
                        debugger or loomcc-emu's --profile; the code stays the same
  --listing=FILE        for a ROM: write the assembly it is made of, too
  --report=FILE         write how many bytes of ROM and RAM each function, table
                        and variable takes
  -w                    no warnings
  -Wno-pointer-sign     no warnings for char * given as unsigned char * and so on
  -Werror               a warning is an error
  -Wall, -Wextra, ...   accepted; loomcc's warnings are always on
  -MMD, -MF FILE        write make dependencies (to the output's name with .d)
  -F, -H                816-tcc's memory maps: FastROM (the default; also
                        right for SlowROM), HiROM
  --entry=NAME          the function the startup code calls (default main)
  --asm=FILE.asm        one of the program's assembly files. Give all of them:
                        a C function that none of them names is as good as static
  --whole-program       the same for a program without assembly files
  --export=NAME         a function that is called from elsewhere all the same
  --asm-callbacks=FILE.asm     hand assembly whose jsl targets are C functions
  --stack-budget=BYTES  hardware stack the program may use (default 7632)
  --title=TEXT          a ROM's name in its header (default: from -o)
  --slowrom             a ROM for a slow cartridge
  --sram=KB             battery-backed memory
  --pal                 a ROM for European consoles
  --generated-header    do not use the hdr.asm that is in this folder
  --pvsneslib=DIR       where PVSnesLib is (default: $PVSNESLIB_HOME)
  --standalone          no PVSnesLib: loomcc's own start-up code, standard
                        functions and <snesio.h>
  --long-long=64        standard C's long long, for -fsyntax-only and --run-ir;
                        by default it has 32 bits, as in 816-tcc
  --no-target-macros    do not predefine __loomcc__, __65816__, ...
  --help, --version

https://github.com/rje/loomcc
";

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Mode {
    Preprocess,
    Tokens,
    /// Parse and type-check only.
    SyntaxOnly,
    /// Parse and print the AST back as C.
    PrintAst,
    /// Whole program to IR, printed.
    EmitIr,
    /// Whole program to WLA-DX assembly.
    Assembly,
    /// Whole program, its assembly and PVSnesLib to a ROM.
    Rom,
    /// Whole program to IR, then run `main` in the interpreter.
    Interpret,
}

#[derive(Debug)]
pub struct Args {
    pub inputs: Vec<PathBuf>,
    pub pp: Options,
    pub mode: Mode,
    pub output: Option<PathBuf>,
    pub opt: u8,
    /// -Os: small code before fast code.
    pub small: bool,
    pub quiet: crate::Quiet,
    /// -g: label code with the lines it comes from.
    pub places: bool,
    /// Not with `-fno-builtin`.
    pub builtin: bool,
    /// Where to write what takes how many bytes.
    pub report: Option<PathBuf>,
    /// Where to write the assembly of a ROM.
    pub listing: Option<PathBuf>,
    pub warnings_are_errors: bool,
    /// Where to write make dependencies.
    pub depfile: Option<PathBuf>,
    pub hirom: bool,
    pub entry: String,
    /// Hand-written assembly whose `jsl` targets are C functions called back
    /// while the assembly runs (frames must stay disjoint).
    pub asm_callbacks: Vec<PathBuf>,
    /// `asm` holds all the assembly of the program.
    pub whole_program: bool,
    pub asm: Vec<PathBuf>,
    pub exports: Vec<String>,
    /// Hardware stack bytes available (recursion is reported against it).
    pub stack_budget: u32,
    /// For a ROM.
    pub header: Header,
    pub ignore_header: bool,
    pub pvsneslib: Option<PathBuf>,
    /// With loomcc's own library in its place.
    pub standalone: bool,
}

#[derive(Debug)]
pub enum Command {
    Compile(Box<Args>),
    Help,
    Version,
}

const STANDARDS: [&str; 17] = [
    "c89",
    "c90",
    "c99",
    "c11",
    "c17",
    "c18",
    "gnu89",
    "gnu90",
    "gnu99",
    "gnu11",
    "gnu17",
    "gnu18",
    "ansi",
    "iso9899:1990",
    "iso9899:1999",
    "iso9899:2011",
    "iso9899:2017",
];

pub fn parse(argv: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut a = Args {
        inputs: Vec::new(),
        pp: Options { target_macros: true, ..Default::default() },
        mode: Mode::Preprocess,
        output: None,
        opt: 2,
        small: false,
        quiet: Default::default(),
        places: false,
        builtin: true,
        report: None,
        listing: None,
        warnings_are_errors: false,
        depfile: None,
        hirom: false,
        entry: "main".into(),
        asm_callbacks: Vec::new(),
        whole_program: false,
        asm: Vec::new(),
        exports: Vec::new(),
        stack_budget: 7632,
        header: Default::default(),
        ignore_header: false,
        pvsneslib: None,
        standalone: false,
    };
    let mut mode: Option<(Mode, String)> = None;
    let (mut nostdinc, mut deps, mut depfile) = (false, false, None);
    let mut it = argv.into_iter();
    while let Some(arg) = it.next() {
        // The value of `-Xvalue` or `-X value`.
        let mut value = |flag: &str| -> Option<Result<String, String>> {
            let rest = arg.strip_prefix(flag)?;
            Some(if rest.is_empty() { it.next().ok_or_else(|| format!("{flag} needs a value")) } else { Ok(rest.to_string()) })
        };
        if let Some(v) = value("-iquote") {
            a.pp.quote_dirs.push(v?.into());
            continue;
        }
        if let Some(v) = value("-isystem") {
            a.pp.system_dirs.push(v?.into());
            continue;
        }
        if let Some(v) = value("-I") {
            a.pp.include_dirs.push(v?.into());
            continue;
        }
        if let Some(v) = value("-D") {
            let d = v?;
            a.pp.defines.push(match d.split_once('=') {
                Some((n, v)) => Define::Set(n.into(), Some(v.into())),
                None => Define::Set(d, None),
            });
            continue;
        }
        if let Some(v) = value("-U") {
            a.pp.defines.push(Define::Unset(v?));
            continue;
        }
        if let Some(v) = value("-o") {
            let v = v?;
            a.output = (v != "-").then(|| v.into());
            continue;
        }
        if let Some(v) = value("-MF") {
            depfile = Some(PathBuf::from(v?));
            continue;
        }
        if let Some(n) = arg.strip_prefix("--stack-budget=") {
            a.stack_budget = n.parse().map_err(|_| format!("--stack-budget needs a byte count, not '{n}'"))?;
            continue;
        }
        if let Some(f) = arg.strip_prefix("--asm-callbacks=") {
            a.asm_callbacks.push(f.into());
            continue;
        }
        if let Some(f) = arg.strip_prefix("--asm=") {
            a.asm.push(f.into());
            a.whole_program = true;
            continue;
        }
        if let Some(n) = arg.strip_prefix("--export=") {
            a.exports.push(n.into());
            continue;
        }
        if let Some(n) = arg.strip_prefix("--entry=") {
            a.entry = n.into();
            continue;
        }
        if let Some(f) = arg.strip_prefix("--listing=") {
            a.listing = Some(f.into());
            continue;
        }
        if let Some(f) = arg.strip_prefix("--report=") {
            a.report = Some(f.into());
            continue;
        }
        if let Some(t) = arg.strip_prefix("--title=") {
            a.header.title = Some(t.into());
            continue;
        }
        if let Some(n) = arg.strip_prefix("--sram=") {
            a.header.sram = n.parse().ok().filter(|n| *n <= 128).ok_or(format!("--sram needs a number of KB up to 128, not '{n}'"))?;
            continue;
        }
        if let Some(d) = arg.strip_prefix("--pvsneslib=") {
            a.pvsneslib = Some(d.into());
            continue;
        }
        if let Some(s) = arg.strip_prefix("-std=") {
            if !STANDARDS.contains(&s) {
                return Err(format!("unknown standard '{s}' (loomcc compiles C17)"));
            }
            continue;
        }
        let m = match arg.as_str() {
            "-E" => Mode::Preprocess,
            "-S" => Mode::Assembly,
            "-fsyntax-only" => Mode::SyntaxOnly,
            "--emit-ir" => Mode::EmitIr,
            "--run-ir" | "--interpret" => Mode::Interpret,
            "--print-ast" => Mode::PrintAst,
            "--tokens" => Mode::Tokens,
            other => {
                match other {
                    "--help" | "-h" => return Ok(Command::Help),
                    "--version" => return Ok(Command::Version),
                    "-O0" => a.opt = 0,
                    "-O" | "-O1" => a.opt = 1,
                    "-O2" | "-O3" | "-Os" | "-Oz" => (a.opt, a.small) = (2, matches!(other, "-Os" | "-Oz")),
                    "-nostdinc" => nostdinc = true,
                    "--no-target-macros" => a.pp.target_macros = false,
                    "--long-long=32" => a.pp.long_long_64 = false,
                    "--long-long=64" => a.pp.long_long_64 = true,
                    "--whole-program" => a.whole_program = true,
                    "--slowrom" => a.header.slow = true,
                    "--pal" => a.header.pal = true,
                    "--standalone" => a.standalone = true,
                    "--generated-header" => a.ignore_header = true,
                    "-w" => a.quiet.all = true,
                    "-g" => a.places = true,
                    "-fno-builtin" => a.builtin = false,
                    "-fbuiltin" => a.builtin = true,
                    "-Werror" => a.warnings_are_errors = true,
                    "-MMD" | "-MD" => deps = true,
                    "-F" | "-ansi" | "-pedantic" => {}
                    "-H" => a.hirom = true,
                    "-c" => return Err("loomcc writes assembly, not objects: use -S with all the program's C files, then wla-65816".into()),
                    o if o.starts_with("-O") => return Err(format!("unknown optimisation level {o} (-O0, -O1, -O2 or -Os)")),
                    "-Wno-pointer-sign" => a.quiet.pointer_sign = true,
                    o if o.starts_with("-W") => {}
                    o if o.starts_with('-') && o.len() > 1 => return Err(format!("unknown option {o}")),
                    file => a.inputs.push(file.into()),
                }
                continue;
            }
        };
        if let Some((_, first)) = mode.as_ref().filter(|(old, _)| *old != m) {
            return Err(format!("{first} and {arg} cannot be combined"));
        }
        mode = Some((m, arg));
    }
    let rom = a.output.as_ref().and_then(|o| o.extension()).is_some_and(|e| e.eq_ignore_ascii_case("sfc") || e.eq_ignore_ascii_case("smc"));
    a.mode = match mode {
        Some((m, _)) => m,
        None if rom => Mode::Rom,
        None => return Err("say what to do: -o game.sfc to make a ROM, -S to compile, -E to preprocess, -fsyntax-only to check (see --help)".into()),
    };
    if a.mode == Mode::Rom {
        let asm = |f: &PathBuf| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("asm") || e.eq_ignore_ascii_case("s"));
        let (hand, c) = std::mem::take(&mut a.inputs).into_iter().partition(asm);
        a.asm.extend::<Vec<_>>(hand);
        a.inputs = c;
        a.whole_program = true;
    } else if a.header != Header::default() {
        return Err("--title, --slowrom, --sram and --pal are for making a ROM (-o game.sfc)".into());
    }
    if a.inputs.is_empty() {
        return Err("no input files".into());
    }
    if let Some(f) = a.inputs.iter().find(|f| f.extension().is_some_and(|e| matches!(e.to_str(), Some("asm" | "s" | "obj" | "o")))) {
        return Err(format!("{}: not a C file (assembly is for making a ROM: -o game.sfc)", f.display()));
    }
    if deps || depfile.is_some() {
        a.depfile = Some(match (depfile, &a.output) {
            (Some(f), _) => f,
            (None, Some(o)) => o.with_extension("d"),
            (None, None) => a.inputs[0].with_extension("d"),
        });
    }
    if a.pp.target_macros {
        // (As gcc has them.)
        let names = [("__OPTIMIZE__", a.opt > 0), ("__OPTIMIZE_SIZE__", a.small)];
        names.iter().filter(|n| n.1).for_each(|n| a.pp.defines.insert(0, Define::Set(n.0.into(), None)));
    }
    if a.standalone {
        if a.pvsneslib.is_some() {
            return Err("--standalone is without PVSnesLib: leave out --pvsneslib".into());
        }
        a.pp.defines.insert(0, Define::Set("__LOOMCC_STANDALONE__".into(), None));
        if a.header.slow {
            a.pp.defines.insert(0, Define::Set("__LOOMCC_SLOWROM__".into(), None));
        }
        crate::rom::add_own_library(&mut a.pp);
    }
    if !nostdinc {
        crate::add_builtin_headers(&mut a.pp);
    }
    Ok(Command::Compile(Box::new(a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Result<Args, String> {
        match parse(s.split_whitespace().map(String::from))? {
            Command::Compile(a) => Ok(*a),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn values_may_be_joined_or_separate() {
        let a = args("-S -O0 -Iinc -I inc2 -DA -D B=2 x.c y.c -o out.asm").unwrap();
        assert_eq!(a.pp.include_dirs, [PathBuf::from("inc"), "inc2".into()]);
        assert_eq!(a.pp.defines.len(), 2);
        assert_eq!(a.inputs.len(), 2);
        assert_eq!(a.output, Some("out.asm".into()));
        assert_eq!(args("-S a.c -o -").unwrap().output, None);
    }

    #[test]
    fn mistakes_are_errors() {
        for (cmd, what) in [
            ("x.c", "say what to do"),
            ("-S", "no input files"),
            ("-S -O7 x.c", "unknown optimisation level"),
            ("-S -E x.c", "cannot be combined"),
            ("-S --wat x.c", "unknown option"),
            ("-S -std=c++20 x.c", "unknown standard"),
            ("-S x.c -o", "needs a value"),
            ("x.c -o x.sfc -S --title=A", "--title"),
            ("-c x.c", "not objects"),
            ("-S x.c y.asm", "not a C file"),
            ("x.c -o x.sfc --standalone --pvsneslib=p", "leave out"),
        ] {
            let e = args(cmd).unwrap_err();
            assert!(e.contains(what), "{cmd}: {e}");
        }
    }

    #[test]
    fn a_rom_by_its_name() {
        let a = args("x.c art.asm -o x.sfc").unwrap();
        assert!(matches!(a.mode, Mode::Rom));
        assert_eq!((a.inputs.len(), a.asm.len()), (1, 1));
        assert!(!matches!(args("-S x.c -o x.sfc").unwrap().mode, Mode::Rom));
    }

    #[test]
    fn dependency_file_names() {
        assert_eq!(args("-S -MMD x.c -o b/x.asm").unwrap().depfile, Some("b/x.d".into()));
        assert_eq!(args("-S -MF d x.c").unwrap().depfile, Some("d".into()));
        assert_eq!(args("-S x.c").unwrap().depfile, None);
    }
}
