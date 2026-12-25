//! loomcc's compilation pipeline, shared by the CLI and the tests.

pub mod args;
pub mod rom;
pub mod testbed;

/// loomcc's own freestanding headers, part of the program so that it runs
/// from anywhere. They appear under this name in messages.
pub(crate) const BUILTIN_DIR: &str = "<loomcc>";
const BUILTIN_HEADERS: &[(&str, &str)] = &[
    ("assert.h", include_str!("../include/assert.h")),
    ("float.h", include_str!("../include/float.h")),
    ("limits.h", include_str!("../include/limits.h")),
    ("math.h", include_str!("../include/math.h")),
    ("snesio.h", include_str!("../include/snesio.h")),
    ("stdarg.h", include_str!("../include/stdarg.h")),
    ("stdbool.h", include_str!("../include/stdbool.h")),
    ("stddef.h", include_str!("../include/stddef.h")),
    ("stdint.h", include_str!("../include/stdint.h")),
    ("stdio.h", include_str!("../include/stdio.h")),
    ("stdlib.h", include_str!("../include/stdlib.h")),
    ("string.h", include_str!("../include/string.h")),
];

pub fn add_builtin_headers(pp: &mut Options) {
    let dir = Path::new(BUILTIN_DIR);
    pp.implementation_dirs.push(dir.into());
    pp.virtual_files.extend(BUILTIN_HEADERS.iter().map(|(n, text)| (dir.join(n), *text)));
}

pub fn is_builtin_header(p: &Path) -> bool {
    p.starts_with(BUILTIN_DIR)
}

/// Which warnings to leave out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quiet {
    pub all: bool,
    pub pointer_sign: bool,
}

/// The diagnostics to show; the notes of a warning left out go too.
pub fn shown(diags: &[Diag], quiet: Quiet) -> Vec<&Diag> {
    let mut hidden = false;
    diags
        .iter()
        .filter(|d| {
            if d.level != Level::Note {
                hidden = d.level == Level::Warning && (quiet.all || quiet.pointer_sign && d.msg.ends_with("[-Wpointer-sign]"));
            }
            !hidden
        })
        .collect()
}

use loomcc_pp::{Diag, Level, Options, Preprocessor, SourceMap, Token};
use loomcc_sema::types::Layout;
use std::path::Path;

pub struct Preprocessed {
    pub tokens: Vec<Token>,
    pub sources: SourceMap,
    pub diags: Vec<Diag>,
    /// Every file read.
    pub included: Vec<std::path::PathBuf>,
}

impl Preprocessed {
    pub fn has_errors(&self) -> bool {
        self.diags.iter().any(|d| d.level == Level::Error)
    }

    pub fn render(&self, diags: &[Diag]) -> String {
        diags.iter().map(|d| self.sources.render(d) + "\n").collect()
    }
}

pub fn preprocess(path: &Path, opts: &Options) -> Result<Preprocessed, String> {
    let mut pp = Preprocessor::new(opts.clone());
    let tokens = pp.run_file(path)?;
    Ok(Preprocessed { tokens, diags: std::mem::take(&mut pp.diags), sources: std::mem::take(&mut pp.sources), included: std::mem::take(&mut pp.included) })
}

pub struct Parsed {
    pub pre: Preprocessed,
    pub unit: loomcc_parse::ast::TranslationUnit,
    pub diags: Vec<Diag>,
}

pub fn parse(path: &Path, opts: &Options) -> Result<Parsed, String> {
    let pre = preprocess(path, opts)?;
    let (unit, diags) = loomcc_parse::parse(&pre.tokens);
    Ok(Parsed { pre, unit, diags })
}

pub struct Checked {
    pub parsed: Parsed,
    pub unit: loomcc_sema::hir::Unit,
    pub diags: Vec<Diag>,
}

impl Checked {
    /// Every diagnostic (preprocessor, parser, sema), rendered.
    pub fn render_all(&self) -> String {
        let p = &self.parsed;
        let mut s = p.pre.render(&p.pre.diags);
        s.push_str(&p.pre.render(&p.diags));
        s.push_str(&p.pre.render(&self.diags));
        s
    }

    pub fn has_errors(&self) -> bool {
        self.parsed.pre.has_errors() || self.parsed.diags.iter().chain(&self.diags).any(|d| d.level == Level::Error)
    }
}

pub fn layout(opts: &Options) -> Layout {
    let layout = if opts.long_long_64 { Layout::long_long_64() } else { Layout::snes() };
    // Nothing there was made with 816-tcc.
    let own = opts.defines.iter().any(|d| matches!(d, loomcc_pp::Define::Set(n, _) if n == "__LOOMCC_STANDALONE__"));
    Layout { packed: own, ..layout }
}

/// What the compiler has done by functions, floating point, is C too, and
/// becomes part of the programs that need it.
const RUNTIME: [(&str, &str); 5] = [
    ("float.c", include_str!("../runtime/float.c")),
    ("math.c", include_str!("../runtime/math.c")),
    ("random.c", include_str!("../runtime/random.c")),
    ("sprites.c", include_str!("../runtime/sprites.c")),
    ("text.c", include_str!("../runtime/text.c")),
];
/// Part of text.c and stdio.c.
pub(crate) const FORMAT: (&str, &str) = ("format.h", include_str!("../runtime/format.h"));
/// The functions of math.c. (The program may have one of its own.)
const MATH: &str = "acos asin atan atan2 ceil cos exp fabs floor fmax fmin fmod frexp hypot ldexp log log10 log2 modf pow round sin sqrt tan trunc";

/// A function of PVSnesLib that loomcc has too: the file, its name, the bytes
/// of the result and of each parameter, and whether there are more.
type Replaced = (&'static str, &'static str, u64, &'static [u64], bool);
const REPLACED: [Replaced; 10] = [
    ("sprites.c", "oamSet", 0, &[2, 2, 2, 1, 1, 1, 2, 1], false),
    ("sprites.c", "oamSetXY", 0, &[2, 2, 2], false),
    ("sprites.c", "oamSetEx", 0, &[2, 1, 1], false),
    ("sprites.c", "oamSetAttr", 0, &[2, 2, 2, 2, 1], false),
    ("sprites.c", "oamSetVisible", 0, &[2, 1], false),
    ("sprites.c", "oamSetGfxOffset", 0, &[2, 2], false),
    ("sprites.c", "oamFlip", 0, &[2, 1, 1], false),
    ("random.c", "rand", 2, &[], false),
    ("text.c", "sprintf", 2, &[4, 4], true),
    ("text.c", "consoleDrawText", 0, &[2, 2, 4], true),
];
/// Variables of PVSnesLib that these files use and its headers do not declare.
pub const TEXT_VARIABLES: [&str; 2] = ["txt_pal_adr", "txt_vram_offset"];
pub const RANDOM_VARIABLES: [&str; 1] = ["snes_rand_seed"];

/// Which functions of PVSnesLib loomcc's own are used for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Replace {
    pub sprites: bool,
    pub text: bool,
    pub random: bool,
}

/// The runtime for a program that calls functions which it does not define.
fn runtime(called: &[String], units: &[loomcc_sema::hir::Unit], replace: Replace) -> Vec<loomcc_sema::hir::Unit> {
    // Not some other function of that name, in assembly.
    let real = |name: &str| {
        let math = MATH.split(' ').any(|n| n == name);
        let mut all = units.iter().flat_map(|u| u.globals.iter().filter(|g| g.is_func && g.name == name).map(move |g| (u, g)));
        math && all.any(|(u, g)| u.types.sig(g.ty).is_some_and(|s| u.types.is_float(s.ret) || s.params.iter().any(|p| u.types.is_float(*p))))
    };
    let math = called.iter().any(|n| real(n));
    let float = math || called.iter().any(|n| n.starts_with("lcc_f") || n == "lcc_itof" || n == "lcc_utof");
    // As PVSnesLib's headers have them, in every file.
    let globals = || units.iter().flat_map(|u| u.globals.iter().map(move |g| (u, g)));
    let same = |&(_, name, ret, params, variadic): &Replaced| {
        globals().filter(|(_, g)| g.name == name).all(|(u, g)| {
            let size = |t| if u.types.is_void(t) { 0 } else { u.types.size(t) };
            u.types
                .sig(g.ty)
                .is_some_and(|s| s.proto && size(s.ret) == ret && s.variadic == variadic && s.params.iter().map(|p| size(*p)).eq(params.iter().copied()))
        })
    };
    let sprites = replace.sprites && globals().any(|(_, g)| g.name == "oamMemory" && !g.defined);
    let replaced = |file: &str| REPLACED.iter().any(|r| r.0 == file && called.iter().any(|c| c == r.1) && same(r));
    let mut opts = Options::default();
    add_builtin_headers(&mut opts);
    let path = |name: &str| Path::new(BUILTIN_DIR).join(name);
    opts.virtual_files.extend(RUNTIME.map(|(n, text)| (path(n), text)));
    opts.virtual_files.insert(path(FORMAT.0), FORMAT.1);
    let wanted = |name: &str| match name {
        "math.c" => math,
        "sprites.c" => sprites && replaced(name),
        "text.c" => replace.text && replaced(name),
        "random.c" => replace.random && replaced(name),
        _ => float,
    };
    let files = RUNTIME.iter().filter(|(n, _)| wanted(n));
    let checked = files.filter_map(|(n, _)| check(&path(n), &opts).ok());
    let mut found: Vec<_> = checked
        .map(|c| {
            assert!(!c.has_errors(), "{}", c.render_all());
            loomcc_sema::hir::Unit { runtime: true, ..c.unit }
        })
        .collect();
    // One that the program declares in another way is another one.
    for g in found.iter_mut().flat_map(|u| &mut u.globals) {
        if REPLACED.iter().any(|r| r.1 == g.name && !same(r)) {
            (g.func, g.defined) = (None, false);
        }
    }
    found
}

pub fn check(path: &Path, opts: &Options) -> Result<Checked, String> {
    let parsed = parse(path, opts)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (unit, diags) = loomcc_sema::check(&parsed.unit, &name, layout(opts));
    Ok(Checked { parsed, unit, diags })
}

/// The variables in the headers of PVSnesLib (4.6.0 and 4.8.0) that it keeps in
/// the first 8 KB of bank 0 or in bank $7E, where all of the program's are; and
/// those of runtime/start.asm.
const LIBRARY_VARIABLES: &str = "
HDMATable16 bg0gfxaddr bg1gfxaddr bg2gfxaddr bg3gfxaddr bg_L1 lag_frame_counter mapheight mapupdbuf
mapwidth mirrorINIDISP mouseButton mouseConnect mousePressed mousePreviousPressed
mouseRequestChangeSensitivity mouseSensitivity mouse_x mouse_y nmi_handler oamMemory oambuffer
objbuffers objfriction objgetid objgravity objptr objtokill pad_keys pad_keysdown pad_keysold
scope_centerh scope_centerv scope_down scope_held scope_holddelay scope_last scope_now
scope_repdelay scope_shoth scope_shothraw scope_shotv scope_shotvraw scope_sinceshot scr_txt_dirty
scr_txt_font_map snes_50hz snes_fps snes_frame_count snes_mouse snes_mplay5 snes_rand_seed snes_sscope
snes_vblank_count txt_pal_adr txt_vram_offset vblank_flag videoMode videoModeSub x_pos y_pos
lcc_in_interrupt lcc_line_handler lcc_music lcc_text lcc_text_map lcc_text_rows
";

/// What to compile, and how.
pub struct Request<'a> {
    /// The names that the program's assembly defines.
    pub in_assembly: &'a std::collections::HashSet<String>,
    /// All the translation units of the program.
    pub paths: &'a [std::path::PathBuf],
    /// And those of its library: no warnings about them, and what the program
    /// defines itself is not taken from there.
    pub library: &'a [std::path::PathBuf],
    pub pp: &'a Options,
    /// Prefix for the names of file-scope statics.
    pub prefix: &'a str,
    pub opt_level: u8,
    /// Small code before fast code.
    pub small: bool,
    /// Functions to inline nothing into.
    pub no_inline_into: &'a std::collections::HashSet<String>,
    /// The names code outside the program may use, when that is known: a
    /// function not among them is as good as `static`.
    pub public: Option<&'a std::collections::HashSet<String>>,
    pub quiet: Quiet,
    /// Functions of PVSnesLib that loomcc has too become part of the program.
    pub replace: Replace,
    /// Mark code with the lines it comes from.
    pub places: bool,
}

/// The result of compiling a set of files.
#[derive(Default)]
pub struct Compiled {
    pub module: Option<loomcc_ir::Module>,
    pub messages: String,
    pub warnings: usize,
    pub failed: bool,
    /// Every file read.
    pub included: Vec<std::path::PathBuf>,
}

impl Compiled {
    fn report(&mut self, sources: &SourceMap, diags: &[Diag], quiet: Quiet) {
        for d in shown(diags, quiet) {
            self.messages.push_str(&sources.render(d));
            self.messages.push('\n');
            self.failed |= d.level == Level::Error;
            self.warnings += (d.level == Level::Warning) as usize;
        }
    }
}

/// Front end, lowering and the optimiser for a whole program.
pub fn compile_ir(r: &Request) -> Compiled {
    let mut out = Compiled::default();
    let mut units = Vec::new();
    let mut sources = Vec::new();
    let mut functions = std::collections::HashSet::new();
    for (n, p) in r.paths.iter().chain(r.library).enumerate() {
        let library = n >= r.paths.len();
        let quiet = if library { Quiet { all: true, ..r.quiet } } else { r.quiet };
        match check(p, r.pp) {
            Ok(c) => {
                let pre = c.parsed.pre;
                for diags in [&pre.diags, &c.parsed.diags, &c.diags] {
                    out.report(&pre.sources, diags, quiet);
                }
                out.included.extend(pre.included);
                sources.push(pre.sources);
                let mut unit = c.unit;
                // (Not the library's own, where loomcc's is used.)
                let named = |n: &str| r.public.is_some_and(|p| p.contains(n));
                for g in unit.globals.iter_mut().filter(|g| library && r.replace.text && r.opt_level > 0 && g.name == "sprintf" && !named(&g.name)) {
                    (g.func, g.defined) = (None, false);
                }
                for g in unit.globals.iter_mut().filter(|g| g.func.is_some() && g.linkage == loomcc_sema::hir::Linkage::External) {
                    if !functions.insert(g.name.clone()) {
                        (g.func, g.defined) = (None, false);
                        let text = format!("another file defines '{}' too: that function is used, and not this one", g.name);
                        out.report(sources.last().unwrap(), &[Diag::warning(g.loc, text)], quiet);
                    }
                }
                if r.places {
                    unit.files = sources.last().unwrap().files.iter().map(|f| f.name.clone()).collect();
                }
                units.push(unit);
            }
            Err(e) => {
                out.messages.push_str(&format!("loomcc: {e}\n"));
                out.failed = true;
            }
        }
    }
    if out.failed {
        return out;
    }
    let (mut m, mut diags) = loomcc_ir::lower::lower_units_prefixed(&units, r.prefix);
    let called: Vec<String> = m.extern_funcs.iter().map(|e| e.0.clone()).collect();
    let runtime = runtime(&called, &units, if r.opt_level > 0 { r.replace } else { Replace::default() });
    if !runtime.is_empty() {
        let n = units.len();
        units.extend(runtime);
        for g in units[n..].iter_mut().flat_map(|u| &mut u.globals).filter(|g| functions.contains(&g.name)) {
            (g.func, g.defined) = (None, false);
        }
        (m, diags) = loomcc_ir::lower::lower_units_prefixed(&units, r.prefix);
        diags.retain(|d| d.0 < n);
    }
    m.near_externs = LIBRARY_VARIABLES.split_whitespace().filter(|n| !r.in_assembly.contains(*n)).map(String::from).collect();
    for (ui, d) in &diags {
        out.report(&sources[*ui], std::slice::from_ref(d), r.quiet);
    }
    for w in loomcc_ir::calls::agree(&mut m).into_iter().filter(|_| !r.quiet.all) {
        out.messages.push_str(&format!("loomcc: warning: {w}\n"));
        out.warnings += 1;
    }
    let mut public = r.public.cloned();
    if let Some(public) = &mut public {
        public.extend(m.asm_names().map(String::from));
        for f in &mut m.funcs {
            f.exported &= public.contains(&f.name);
        }
    }
    if !out.failed {
        // For loomcc's own tests: check the IR after each pass.
        let check = cfg!(debug_assertions) || std::env::var_os("LOOMCC_CHECK_IR").is_some();
        loomcc_opt::optimize_module(
            &mut m,
            &loomcc_opt::Options { level: r.opt_level, small: r.small, inline: true, no_inline_into: r.no_inline_into.clone(), public, check },
        );
    }
    if let Err(e) = loomcc_ir::verify::verify_module(&m) {
        out.messages.push_str(&format!("loomcc: internal IR error: {e}\n"));
        out.failed = true;
    }
    out.module = Some(m);
    out
}
