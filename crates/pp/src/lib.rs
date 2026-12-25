//! loomcc-pp: the C17 lexer and preprocessor.
//!
//! `Preprocessor::run` turns a main file into a flat token stream (phase 4
//! output; string concatenation and number conversion are the parser's).

pub mod expr;
pub mod lex;
pub mod print;
pub mod token;

use loomcc_picture::Part;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub use token::{Loc, Punct, Token, TokenKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Note,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub level: Level,
    pub loc: Loc,
    pub msg: String,
}

impl Diag {
    pub fn error(loc: Loc, msg: impl Into<String>) -> Diag {
        Diag { level: Level::Error, loc, msg: msg.into() }
    }
    pub fn warning(loc: Loc, msg: impl Into<String>) -> Diag {
        Diag { level: Level::Warning, loc, msg: msg.into() }
    }
}

#[derive(Debug, Clone)]
pub struct SourceFile {
    pub path: PathBuf,
    /// The name `__FILE__` expands to (the path as found).
    pub name: String,
    pub text: Rc<str>,
}

#[derive(Debug, Default, Clone)]
pub struct SourceMap {
    pub files: Vec<SourceFile>,
    /// `#line` mappings per file: from physical line `phys` on, line numbers
    /// count from `line` and the file is called `name` (when set).
    pub line_maps: HashMap<u32, Vec<LineMap>>,
}

#[derive(Debug, Clone)]
pub struct LineMap {
    pub phys: u32,
    pub line: u32,
    pub name: Option<String>,
}

impl SourceMap {
    pub fn add(&mut self, path: PathBuf, name: String, text: String) -> u32 {
        self.files.push(SourceFile { path, name, text: text.into() });
        (self.files.len() - 1) as u32
    }

    /// The (file name, line) a location reports after `#line`.
    pub fn logical(&self, loc: Loc) -> (String, u32) {
        let base = self.files.get(loc.file as usize).map(|f| f.name.clone()).unwrap_or_else(|| "<unknown>".into());
        let mut name = base;
        let mut line = loc.line;
        if let Some(maps) = self.line_maps.get(&loc.file) {
            if let Some(m) = maps.iter().rev().find(|m| m.phys <= loc.line) {
                line = m.line.saturating_add(loc.line.saturating_sub(m.phys));
                if let Some(n) = &m.name {
                    name = n.clone();
                } else if let Some(prev) = maps.iter().rev().filter(|x| x.phys <= m.phys).find_map(|x| x.name.clone()) {
                    name = prev;
                }
            }
        }
        (name, line)
    }

    pub fn describe(&self, loc: Loc) -> String {
        let (name, line) = self.logical(loc);
        format!("{}:{}:{}", name, line, loc.col)
    }

    pub fn render(&self, d: &Diag) -> String {
        let level = match d.level {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Note => "note",
        };
        format!("{}: {}: {}", self.describe(d.loc), level, d.msg)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `-iquote` directories (searched for `"..."` only, after the includer's
    /// directory).
    pub quote_dirs: Vec<PathBuf>,
    /// `-I` directories.
    pub include_dirs: Vec<PathBuf>,
    /// `-isystem` / built-in directories, searched last.
    pub system_dirs: Vec<PathBuf>,
    /// The implementation's own standard headers: searched *first* for
    /// `<...>` includes (so `<stdint.h>` is loomcc's, not an SDK's that
    /// assumes another compiler's type sizes).
    pub implementation_dirs: Vec<PathBuf>,
    /// Files that are not on disk (the implementation's headers).
    pub virtual_files: HashMap<PathBuf, &'static str>,
    /// `-D name[=value]` and `-U name`, in command-line order.
    pub defines: Vec<Define>,
    /// Predefine the loomcc target macros (`__loomcc__`, `__65816__`, ...).
    pub target_macros: bool,
    /// `long long` has 64 bits, not 32.
    pub long_long_64: bool,
}

#[derive(Debug, Clone)]
pub enum Define {
    Set(String, Option<String>),
    Unset(String),
}

#[derive(Debug)]
struct Macro {
    name: Rc<str>,
    /// `None` for an object-like macro.
    params: Option<Vec<Rc<str>>>,
    /// The last parameter collects the variable arguments.
    variadic: bool,
    body: Vec<Token>,
    builtin: Option<Builtin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Builtin {
    File,
    Line,
    Counter,
    Date,
    Time,
    IncludeLevel,
}

#[derive(Debug)]
struct Cond {
    /// Some group of this conditional has been taken.
    taken: bool,
    /// `#else` seen.
    in_else: bool,
    loc: Loc,
}

struct FileCtx {
    file: u32,
    dir: PathBuf,
    /// Which search directory the file was found in (for `#include_next`).
    search_index: Option<usize>,
    cond_depth: usize,
    /// Include-guard detection: the guard macro if the file is
    /// `#ifndef X / #define X ... #endif` with nothing outside.
    guard_state: GuardState,
}

#[derive(Clone, PartialEq, Eq)]
enum GuardState {
    Start,
    InGuard(Rc<str>, usize),
    AfterGuard(Rc<str>),
    NoGuard,
}

/// What follows the file's name in `#embed`.
struct Embed {
    limit: usize,
    offset: usize,
    /// Numbers of 16 bits, low byte first: tile maps, for example.
    words: bool,
    /// Made from a picture, or from sounds or music.
    picture: Option<Part>,
    sound: Option<loomcc_sound::Part>,
    prefix: Vec<Token>,
    suffix: Vec<Token>,
    if_empty: Vec<Token>,
}

/// The end-of-included-file marker's spelling (an `Eof` token with this text).
const END_OF_INCLUDE: &str = "\u{0}end-of-include";

pub struct Preprocessor {
    pub sources: SourceMap,
    pub diags: Vec<Diag>,
    opts: Options,
    macros: HashMap<Rc<str>, Rc<Macro>>,
    /// Pending tokens; the next token is at the end.
    input: Vec<Token>,
    conds: Vec<Cond>,
    files: Vec<FileCtx>,
    pragma_once: HashSet<PathBuf>,
    guards: HashMap<PathBuf, Rc<str>>,
    counter: u32,
    /// Every file path read, in order (for dependency output and tests).
    pub included: Vec<PathBuf>,
    /// Nesting of argument pre-expansion: `#` directives are not processed there.
    in_arg_expansion: usize,
    /// The macros whose replacement is being rescanned, each with the length of
    /// `input` behind its replacement.
    active: Vec<(usize, Rc<str>)>,
    /// The `#` of the directive being processed (for diagnostics).
    directive_loc: Loc,
}

impl Preprocessor {
    pub fn new(opts: Options) -> Preprocessor {
        let mut pp = Preprocessor {
            sources: SourceMap::default(),
            diags: Vec::new(),
            opts,
            macros: HashMap::new(),
            input: Vec::new(),
            conds: Vec::new(),
            files: Vec::new(),
            pragma_once: HashSet::new(),
            guards: HashMap::new(),
            counter: 0,
            included: Vec::new(),
            in_arg_expansion: 0,
            active: Vec::new(),
            directive_loc: Loc::default(),
        };
        pp.predefine();
        pp
    }

    fn predefine(&mut self) {
        let mut text = String::from(
            "#define __STDC__ 1\n\
             #define __STDC_VERSION__ 201710L\n\
             #define __STDC_HOSTED__ 0\n\
             #define __STDC_NO_ATOMICS__ 1\n\
             #define __STDC_NO_COMPLEX__ 1\n\
             #define __STDC_NO_THREADS__ 1\n\
             #define __STDC_NO_VLA__ 1\n\
             #define __STDC_EMBED_NOT_FOUND__ 0\n\
             #define __STDC_EMBED_FOUND__ 1\n\
             #define __STDC_EMBED_EMPTY__ 2\n",
        );
        if self.opts.target_macros {
            text.push_str(
                "#define __loomcc__ 1\n\
                 #define __65816__ 1\n\
                 #define __SNES__ 1\n\
                 #define __CHAR_BIT__ 8\n\
                 #define __SIZEOF_SHORT__ 2\n\
                 #define __SIZEOF_INT__ 2\n\
                 #define __SIZEOF_LONG__ 4\n\
                 #define __SIZEOF_POINTER__ 4\n\
                 #define __INT_MAX__ 32767\n\
                 #define __SCHAR_MAX__ 127\n\
                 #define __SHRT_MAX__ 32767\n\
                 #define __LONG_MAX__ 2147483647L\n\
                 #define __SIZE_TYPE__ unsigned int\n\
                 #define __PTRDIFF_TYPE__ int\n\
                 #define __WCHAR_TYPE__ unsigned short\n\
                 #define __ORDER_LITTLE_ENDIAN__ 1234\n\
                 #define __ORDER_BIG_ENDIAN__ 4321\n\
                 #define __BYTE_ORDER__ __ORDER_LITTLE_ENDIAN__\n",
            );
            text.push_str(if self.opts.long_long_64 {
                "#define __SIZEOF_LONG_LONG__ 8\n#define __LONG_LONG_MAX__ 9223372036854775807LL\n"
            } else {
                "#define __SIZEOF_LONG_LONG__ 4\n#define __LONG_LONG_MAX__ 2147483647LL\n"
            });
        }
        for d in self.opts.defines.clone() {
            match d {
                Define::Set(name, value) => {
                    text.push_str(&format!("#define {} {}\n", name, value.unwrap_or_else(|| "1".into())));
                }
                Define::Unset(name) => text.push_str(&format!("#undef {}\n", name)),
            }
        }
        let file = self.sources.add(PathBuf::from("<built-in>"), "<built-in>".into(), text.clone());
        let toks = lex::tokenize(&text, file, &mut self.diags);
        self.files.push(FileCtx { file, dir: PathBuf::from("."), search_index: None, cond_depth: 0, guard_state: GuardState::NoGuard });
        self.push_tokens(toks);
        // Run the definitions now.
        loop {
            let t = self.next_expanded();
            if t.is_eof() {
                break;
            }
        }
        self.files.clear();
        for (name, b) in [
            ("__FILE__", Builtin::File),
            ("__LINE__", Builtin::Line),
            ("__COUNTER__", Builtin::Counter),
            ("__DATE__", Builtin::Date),
            ("__TIME__", Builtin::Time),
            ("__INCLUDE_LEVEL__", Builtin::IncludeLevel),
        ] {
            let name: Rc<str> = name.into();
            self.macros.insert(name.clone(), Rc::new(Macro { name, params: None, variadic: false, body: Vec::new(), builtin: Some(b) }));
        }
    }

    /// Preprocesses `path` (read from disk).
    pub fn run_file(&mut self, path: &Path) -> Result<Vec<Token>, String> {
        let text = match self.opts.virtual_files.get(path) {
            Some(t) => t.to_string(),
            None => read_source(path).map_err(|e| format!("{}: {}", path.display(), e))?,
        };
        Ok(self.run_source(path, &path.display().to_string(), text))
    }

    /// Preprocesses a main file whose text is given.
    pub fn run_source(&mut self, path: &Path, name: &str, text: String) -> Vec<Token> {
        let file = self.sources.add(path.to_path_buf(), name.to_string(), text.clone());
        self.included.push(path.to_path_buf());
        let toks = lex::tokenize(&text, file, &mut self.diags);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        self.files.push(FileCtx { file, dir, search_index: None, cond_depth: 0, guard_state: GuardState::Start });
        self.push_tokens(toks);
        let mut out = Vec::new();
        loop {
            let t = self.next_expanded();
            let eof = t.is_eof();
            out.push(t);
            if eof {
                break;
            }
        }
        out
    }

    pub fn has_errors(&self) -> bool {
        self.diags.iter().any(|d| d.level == Level::Error)
    }

    pub fn is_defined(&self, name: &str) -> bool {
        self.macros.contains_key(name) || matches!(name, "__has_include" | "__has_include_next" | "__has_embed")
    }

    fn push_tokens(&mut self, mut toks: Vec<Token>) {
        toks.reverse();
        self.input.extend(toks);
    }

    fn error(&mut self, loc: Loc, msg: impl Into<String>) {
        self.diags.push(Diag::error(loc, msg));
    }

    fn next_raw(&mut self) -> Token {
        // A macro's replacement ends when a token after it is wanted.
        while self.active.last().is_some_and(|(rest, _)| *rest >= self.input.len()) {
            self.active.pop();
        }
        match self.input.pop() {
            Some(mut t) => {
                if t.kind == TokenKind::Ident && self.active.iter().any(|(_, name)| *name == t.text) {
                    t.painted = true;
                }
                t
            }
            None => {
                let mut t = Token::new(TokenKind::Eof, "", Loc::default());
                t.bol = true;
                t
            }
        }
    }

    fn peek_raw(&self) -> Option<&Token> {
        self.input.last()
    }

    fn unget(&mut self, t: Token) {
        self.input.push(t);
    }

    /// The rest of the current directive line.
    fn read_line(&mut self) -> Vec<Token> {
        let mut out = Vec::new();
        while let Some(t) = self.peek_raw() {
            if t.bol {
                break;
            }
            out.push(self.next_raw());
        }
        out
    }

    fn skip_line(&mut self) {
        let rest = self.read_line();
        drop(rest);
    }

    fn current_file(&self) -> Option<&FileCtx> {
        self.files.last()
    }

    /// Returns the next fully macro-expanded token.
    pub fn next_expanded(&mut self) -> Token {
        loop {
            let t = self.next_raw();
            if t.kind == TokenKind::Eof {
                if &*t.text == END_OF_INCLUDE {
                    self.end_of_include(&t);
                    continue;
                }
                if self.in_arg_expansion == 0 {
                    if let Some(depth) = self.current_file().map(|f| f.cond_depth) {
                        while self.conds.len() > depth {
                            let c = self.conds.pop().unwrap();
                            self.error(c.loc, "unterminated conditional directive");
                        }
                    }
                }
                return t;
            }
            if t.is_punct(Punct::Hash) && t.bol && !t.expanded && self.in_arg_expansion == 0 {
                self.directive(t);
                continue;
            }
            if self.files.last().is_some_and(|f| matches!(f.guard_state, GuardState::Start)) {
                if let Some(f) = self.files.last_mut() {
                    f.guard_state = GuardState::NoGuard;
                }
            }
            if let Some(f) = self.files.last_mut() {
                if let GuardState::AfterGuard(_) = f.guard_state {
                    f.guard_state = GuardState::NoGuard;
                }
            }
            if t.kind == TokenKind::Other && (&*t.text == "\"" || &*t.text == "'") && self.in_arg_expansion == 0 {
                self.error(t.loc, format!("missing terminating {} character", t.text));
            }
            if t.kind == TokenKind::Char && t.text.trim_start_matches(|c: char| c != '\'') == "''" && self.in_arg_expansion == 0 {
                self.error(t.loc, "empty character constant");
            }
            if t.kind == TokenKind::Ident && self.in_arg_expansion == 0 && (t.is_ident("__VA_ARGS__") || t.is_ident("__VA_OPT__")) {
                self.diags.push(Diag::warning(t.loc, format!("{} can only appear in the expansion of a C99 variadic macro", t.text)));
            }
            if t.kind == TokenKind::Ident && (t.is_ident("__has_include") || t.is_ident("__has_include_next")) {
                self.error(t.loc, format!("{} may only be used in #if and #elif", t.text));
            }
            if t.kind == TokenKind::Ident {
                if let Some(t) = self.try_expand(t) {
                    if t.is_ident("_Pragma") {
                        if let Some(p) = self.pragma_operator(&t) {
                            return p;
                        }
                        continue;
                    }
                    return t;
                }
                continue;
            }
            return t;
        }
    }

    fn end_of_include(&mut self, t: &Token) {
        let ctx = self.files.pop().expect("file stack");
        while self.conds.len() > ctx.cond_depth {
            let c = self.conds.pop().unwrap();
            self.error(c.loc, "unterminated conditional directive");
        }
        let _ = t;
        if let GuardState::AfterGuard(name) = ctx.guard_state {
            let path = self.sources.files[ctx.file as usize].path.clone();
            self.guards.insert(path, name);
        }
    }

    /// If `t` names a macro that may expand here, expands it (pushing the
    /// result back on the input) and returns None; otherwise returns `t`.
    fn try_expand(&mut self, t: Token) -> Option<Token> {
        if t.painted {
            return Some(t);
        }
        let m = match self.macros.get(&*t.text) {
            Some(m) => m.clone(),
            None => return Some(t),
        };
        if let Some(b) = m.builtin {
            let tok = self.builtin_token(b, &t);
            return Some(tok);
        }
        match &m.params {
            None => {
                let body = self.subst(&m, &[], &t);
                self.push_expansion(&m, body, &t);
                None
            }
            Some(_) => {
                // A function-like macro name not followed by `(` is an
                // ordinary identifier. Look past the end of included files
                // only within the same expansion context.
                match self.peek_raw() {
                    Some(n) if n.is_punct(Punct::LParen) => {}
                    _ => return Some(t),
                }
                let lparen = self.next_raw();
                let _ = lparen;
                let args = self.read_args(&m, &t)?;
                let body = self.subst(&m, &args, &t);
                self.push_expansion(&m, body, &t);
                None
            }
        }
    }

    fn push_expansion(&mut self, m: &Macro, mut body: Vec<Token>, origin: &Token) {
        for (i, tok) in body.iter_mut().enumerate() {
            tok.loc = origin.loc;
            tok.expanded = true;
            tok.bol = false;
            if i == 0 {
                tok.space = origin.space;
                tok.bol = origin.bol;
            }
        }
        if body.is_empty() {
            // Keep the spacing of the replaced macro name for the next token
            // (so `-E` output does not glue tokens together).
            if origin.space || origin.bol {
                self.space_before_next();
            }
        }
        self.active.push((self.input.len(), m.name.clone()));
        self.push_tokens(body);
    }

    fn builtin_token(&mut self, b: Builtin, t: &Token) -> Token {
        let (kind, text) = match b {
            Builtin::File => {
                let name = match self.current_file() {
                    Some(f) => {
                        let loc = Loc { file: f.file, ..t.loc };
                        let loc = if t.loc.file == f.file { t.loc } else { loc };
                        self.sources.logical(loc).0
                    }
                    None => String::new(),
                };
                (TokenKind::Str, quote_string(&name))
            }
            Builtin::Line => (TokenKind::Number, self.sources.logical(t.loc).1.to_string()),
            Builtin::Counter => {
                let c = self.counter;
                self.counter += 1;
                (TokenKind::Number, c.to_string())
            }
            Builtin::Date => (TokenKind::Str, "\"Jan  1 2026\"".to_string()),
            Builtin::Time => (TokenKind::Str, "\"00:00:00\"".to_string()),
            Builtin::IncludeLevel => (TokenKind::Number, self.files.len().saturating_sub(1).to_string()),
        };
        let mut out = Token::new(kind, text, t.loc);
        out.space = t.space;
        out.bol = t.bol;
        out.expanded = true;
        out
    }

    /// Reads a macro invocation's arguments (after the `(`), unexpanded.
    fn read_args(&mut self, m: &Macro, name: &Token) -> Option<Vec<Vec<Token>>> {
        let params = m.params.as_ref().unwrap();
        let mut args: Vec<Vec<Token>> = vec![Vec::new()];
        let mut depth = 0;
        loop {
            let t = self.next_raw();
            if t.kind == TokenKind::Eof {
                if &*t.text == END_OF_INCLUDE {
                    // Arguments may not cross a file end; clang allows it with a
                    // pedantic warning, so accept it.
                    self.end_of_include(&t);
                    continue;
                }
                self.error(name.loc, format!("unterminated argument list invoking macro \"{}\"", m.name));
                self.unget(t);
                return None;
            }
            if t.is_punct(Punct::Hash) && t.bol && !t.expanded && self.in_arg_expansion == 0 {
                // A directive inside macro arguments: process it (GCC and clang do).
                self.directive(t);
                continue;
            }
            if t.is_punct(Punct::LParen) {
                depth += 1;
            } else if t.is_punct(Punct::RParen) {
                if depth == 0 {
                    let variadic_slot = if m.variadic { params.len() } else { usize::MAX };
                    // `f()` for a one-parameter macro passes one empty argument.
                    if params.is_empty() && args.len() == 1 && args[0].is_empty() {
                        args.clear();
                    }
                    if m.variadic && args.len() == params.len() - 1 {
                        // C17 6.10.3p4: at least one argument for the `...`
                        // (C23 and GNU relax this).
                        // Not for a body written for the empty case: `__VA_OPT__`
                        // or GNU's `, ## __VA_ARGS__`.
                        let for_empty = m.body.iter().any(|t| t.is_ident("__VA_OPT__"))
                            || m.body.windows(2).any(|w| w[0].is_punct(Punct::HashHash) && w[1].is_ident("__VA_ARGS__"));
                        if params.len() > 1 && !for_empty {
                            self.diags.push(Diag::warning(name.loc, format!("macro \"{}\" requires at least one argument for its '...' in C17", m.name)));
                        }
                        args.push(Vec::new());
                    }
                    if args.len() != params.len() {
                        let _ = variadic_slot;
                        self.error(name.loc, format!("macro \"{}\" requires {} arguments, but {} given", m.name, params.len(), args.len()));
                        return None;
                    }
                    return Some(args);
                }
                depth -= 1;
            } else if t.is_punct(Punct::Comma) && depth == 0 && !(m.variadic && args.len() == params.len()) {
                args.push(Vec::new());
                continue;
            }
            let mut t = t;
            if t.bol {
                t.bol = false;
                t.space = true;
            }
            args.last_mut().unwrap().push(t);
        }
    }

    /// Fully macro-expands a token list in isolation (an argument).
    fn expand_list(&mut self, toks: &[Token]) -> Vec<Token> {
        let saved = std::mem::take(&mut self.input);
        // The replacements this one is part of go on behind the list's end.
        let outside = self.active.iter().map(|(_, name)| (0, name.clone())).collect();
        let saved_active = std::mem::replace(&mut self.active, outside);
        let mut eof = Token::new(TokenKind::Eof, "", Loc::default());
        eof.bol = true;
        self.input.push(eof);
        let mut v: Vec<Token> = toks.to_vec();
        v.reverse();
        self.input.extend(v);
        self.in_arg_expansion += 1;
        let mut out = Vec::new();
        loop {
            let t = self.next_expanded();
            if t.is_eof() && t.text.is_empty() {
                break;
            }
            out.push(t);
        }
        self.in_arg_expansion -= 1;
        self.input = saved;
        self.active = saved_active;
        out
    }

    /// Substitutes arguments into a macro body and performs `#` and `##`.
    fn subst(&mut self, m: &Macro, args: &[Vec<Token>], origin: &Token) -> Vec<Token> {
        let mut expanded = HashMap::new();
        let (list, space) = without_placemarkers(self.subst_items(m, &m.body, args, &mut expanded, origin));
        if space && !list.is_empty() {
            self.space_before_next();
        }
        list
    }

    /// The replacement of `body`, the whole body of `m` or the inside of a
    /// `__VA_OPT__`. `expanded` holds the arguments
    /// expanded so far.
    fn subst_items(&mut self, m: &Macro, body: &[Token], args: &[Vec<Token>], expanded: &mut HashMap<usize, Vec<Token>>, origin: &Token) -> Vec<Item> {
        let params: &[Rc<str>] = m.params.as_deref().unwrap_or(&[]);
        let param_index = |t: &Token| -> Option<usize> {
            if t.kind != TokenKind::Ident {
                return None;
            }
            if m.variadic && &*t.text == "__VA_ARGS__" {
                return Some(params.len() - 1);
            }
            params.iter().position(|p| **p == *t.text)
        };
        let is_paste = |t: Option<&Token>| t.is_some_and(|t| t.is_punct(Punct::HashHash));
        let mut items: Vec<Item> = Vec::new();
        let mut i = 0;
        while i < body.len() {
            let t = &body[i];
            // # param, # __VA_OPT__ ( content )
            let stringized = t.is_punct(Punct::Hash) && m.params.is_some();
            if stringized {
                if let Some(p) = body.get(i + 1).and_then(param_index) {
                    let mut s = Token::new(TokenKind::Str, stringize(&args[p]), t.loc);
                    s.space = t.space;
                    items.push(Item::Token(s));
                    i += 2;
                    continue;
                }
            }
            // __VA_OPT__ ( content )
            let at = i + stringized as usize;
            if m.variadic && body.get(at).is_some_and(|t| t.is_ident("__VA_OPT__")) && body.get(at + 1).is_some_and(|t| t.is_punct(Punct::LParen)) {
                let mut depth = 0;
                let len = body[at + 1..].iter().position(|t| {
                    depth += t.is_punct(Punct::LParen) as i32 - t.is_punct(Punct::RParen) as i32;
                    depth == 0
                });
                let end = len.map_or(body.len(), |n| at + 1 + n);
                let last = params.len() - 1;
                let mut inner = match expanded.entry(last).or_insert_with(|| self.expand_list(&args[last])).is_empty() {
                    true => Vec::new(),
                    false => self.subst_items(m, &body[at + 2..end], args, expanded, origin),
                };
                if stringized {
                    let (text, _) = without_placemarkers(inner);
                    let mut s = Token::new(TokenKind::Str, stringize(&text), t.loc);
                    s.space = t.space;
                    items.push(Item::Token(s));
                } else {
                    match inner.first_mut() {
                        None => inner.push(Item::Placemarker { space: t.space }),
                        Some(Item::Token(first)) => first.space = t.space,
                        Some(Item::Placemarker { space }) => *space = t.space,
                        Some(Item::Paste) => {}
                    }
                    items.extend(inner);
                }
                i = end + 1;
                continue;
            }
            if i > 0 && is_paste(Some(t)) && i + 1 < body.len() {
                items.push(Item::Paste);
                i += 1;
                continue;
            }
            if let Some(p) = param_index(t) {
                let arg = if is_paste(body.get(i + 1)) || i > 0 && is_paste(body.get(i - 1)) {
                    args[p].clone()
                } else {
                    expanded.entry(p).or_insert_with(|| self.expand_list(&args[p])).clone()
                };
                if arg.is_empty() {
                    items.push(Item::Placemarker { space: t.space });
                }
                for (k, mut a) in arg.into_iter().enumerate() {
                    if k == 0 {
                        a.space = t.space;
                    }
                    items.push(Item::Token(a));
                }
                i += 1;
                continue;
            }
            items.push(Item::Token(t.clone()));
            i += 1;
        }
        // Pasting.
        let mut out: Vec<Item> = Vec::new();
        let mut paste = false;
        for item in items {
            if let Item::Paste = item {
                paste = true;
                continue;
            }
            if !std::mem::take(&mut paste) {
                out.push(item);
                continue;
            }
            let pasted = match (out.pop(), item) {
                (Some(Item::Token(l)), Item::Token(r)) => {
                    let text = format!("{}{}", l.text, r.text);
                    let toks = lex::tokenize_fragment(&text, l.loc);
                    if toks.len() != 1 {
                        self.error(origin.loc, format!("pasting \"{}\" and \"{}\" does not give a valid preprocessing token", l.text, r.text));
                        // Keep both tokens (what clang does after the error).
                        out.push(Item::Token(l));
                        Item::Token(r)
                    } else {
                        let mut p = toks.into_iter().next().unwrap();
                        p.space = l.space;
                        Item::Token(p)
                    }
                }
                (Some(Item::Placemarker { space }), Item::Token(r)) => Item::Token(Token { space, ..r }),
                (Some(l), _) => l,
                (None, r) => r,
            };
            out.push(pasted);
        }
        out
    }

    /// The next token has a space before it: one that an expansion to
    /// nothing leaves behind.
    fn space_before_next(&mut self) {
        if let Some(next) = self.input.last_mut() {
            if !next.bol {
                next.space = true;
            }
        }
    }

    // ----------------------------------------------------------------------
    // Directives

    fn directive(&mut self, hash: Token) {
        self.directive_loc = hash.loc;
        let name = match self.peek_raw() {
            Some(t) if !t.bol => self.next_raw(),
            _ => return, // null directive
        };
        if name.kind != TokenKind::Ident {
            if name.kind == TokenKind::Number {
                // `# 33 "file"` line marker (GNU); treat as #line.
                self.skip_line();
                return;
            }
            self.error(name.loc, "invalid preprocessing directive");
            self.skip_line();
            return;
        }
        let depth = self.conds.len();
        if let Some(f) = self.files.last_mut() {
            let reset = match (&f.guard_state, &*name.text) {
                (GuardState::Start, "ifndef") => false,
                (GuardState::Start, _) => true,
                (GuardState::AfterGuard(_), _) => true,
                (GuardState::InGuard(_, d), "elif" | "elifdef" | "elifndef" | "else") => *d + 1 == depth,
                _ => false,
            };
            if reset {
                f.guard_state = GuardState::NoGuard;
            }
        }
        match &*name.text {
            "define" => self.define(),
            "undef" => {
                let line = self.read_line();
                match line.first() {
                    Some(t) if t.is_ident("defined") => self.error(t.loc, "\"defined\" cannot be used as a macro name"),
                    Some(t) if t.kind == TokenKind::Ident => {
                        // 6.10.8p2: predefined macro names may not be undefined.
                        if self.macros.get(&*t.text).is_some_and(|m| m.builtin.is_some() || m.name.starts_with("__STDC")) {
                            self.diags.push(Diag::warning(t.loc, format!("undefining builtin macro \"{}\"", t.text)));
                        }
                        self.macros.remove(&*t.text);
                    }
                    _ => self.error(name.loc, "macro name missing"),
                }
                self.no_extra(&line, 1, "undef");
            }
            "include" | "include_next" | "import" => self.include(&name),
            "embed" => self.embed(&name),
            "if" => {
                let line = self.read_line();
                let v = self.eval_if(&line, &name);
                if let Some(f) = self.files.last_mut() {
                    if f.guard_state == GuardState::Start {
                        f.guard_state = GuardState::NoGuard;
                    }
                }
                self.push_cond(v, hash.loc);
            }
            "ifdef" | "ifndef" => {
                let line = self.read_line();
                let what = name.text.to_string();
                self.no_extra(&line, 1, &what);
                let (defined, guard) = match line.first() {
                    Some(t) if t.kind == TokenKind::Ident => (self.is_defined(&t.text), Some(t.text.clone())),
                    _ => {
                        self.error(name.loc, "macro name missing");
                        (false, None)
                    }
                };
                let want = if &*name.text == "ifdef" { defined } else { !defined };
                let depth = self.conds.len();
                if let Some(f) = self.files.last_mut() {
                    if f.guard_state == GuardState::Start {
                        f.guard_state = match (&*name.text, guard) {
                            ("ifndef", Some(g)) => GuardState::InGuard(g, depth),
                            _ => GuardState::NoGuard,
                        };
                    }
                }
                self.push_cond(want, hash.loc);
            }
            "elif" | "elifdef" | "elifndef" => {
                let line = self.read_line();
                let Some((in_else, taken)) = self.conds.last().map(|c| (c.in_else, c.taken)) else {
                    self.error(name.loc, "#elif without #if");
                    return;
                };
                if in_else {
                    self.error(name.loc, "#elif after #else");
                }
                if taken {
                    self.skip_group();
                } else {
                    let v = match &*name.text {
                        "elif" => self.eval_if(&line, &name),
                        "elifdef" => line.first().is_some_and(|t| self.is_defined(&t.text)),
                        _ => !line.first().is_some_and(|t| self.is_defined(&t.text)),
                    };
                    if v {
                        self.conds.last_mut().unwrap().taken = true;
                    } else {
                        self.skip_group();
                    }
                }
            }
            "else" => {
                let line = self.read_line();
                self.no_extra(&line, 0, "else");
                let Some(c) = self.conds.last_mut() else {
                    self.error(name.loc, "#else without #if");
                    return;
                };
                if c.in_else {
                    let loc = name.loc;
                    self.error(loc, "#else after #else");
                    return;
                }
                c.in_else = true;
                if c.taken {
                    self.skip_group();
                } else {
                    c.taken = true;
                }
            }
            "endif" => {
                let line = self.read_line();
                self.no_extra(&line, 0, "endif");
                let depth = self.files.last().map_or(0, |f| f.cond_depth);
                if self.conds.len() <= depth {
                    self.error(name.loc, "#endif without #if");
                    return;
                }
                self.conds.pop();
                let len = self.conds.len();
                if let Some(f) = self.files.last_mut() {
                    if let GuardState::InGuard(g, d) = &f.guard_state {
                        if *d == len {
                            f.guard_state = GuardState::AfterGuard(g.clone());
                        }
                    }
                }
            }
            "line" => {
                let line = self.read_line();
                self.line_directive(&name, &line);
            }
            "error" => {
                let line = self.read_line();
                let msg = line_text(&line);
                self.error(name.loc, format!("#error {}", msg));
            }
            "warning" => {
                let line = self.read_line();
                let msg = line_text(&line);
                self.diags.push(Diag::warning(name.loc, format!("#warning {}", msg)));
            }
            "pragma" => {
                let line = self.read_line();
                if line.first().is_some_and(|t| t.is_ident("once")) {
                    if let Some(f) = self.current_file() {
                        let p = self.sources.files[f.file as usize].path.clone();
                        self.pragma_once.insert(p);
                    }
                    return;
                }
                let mut t = Token::new(TokenKind::Pragma, line_text(&line), hash.loc);
                t.bol = true;
                self.input.push(t);
                // Deliver the pragma as a token: pop it immediately in the
                // caller's loop by returning; next_expanded will return it
                // since Pragma is not an identifier.
            }
            "ident" | "sccs" | "assert" | "unassert" => self.skip_line(),
            _ => {
                self.error(name.loc, format!("invalid preprocessing directive #{}", name.text));
                self.skip_line();
            }
        }
    }

    fn line_directive(&mut self, name: &Token, line: &[Token]) {
        let next_phys = line.last().map_or(name.loc.line, |t| t.loc.line) + 1;
        let toks = self.expand_list(line);
        let Some(first) = toks.first() else {
            self.error(name.loc, "#line directive requires a simple digit sequence");
            return;
        };
        if first.kind != TokenKind::Number || !first.text.bytes().all(|b| b.is_ascii_digit()) {
            self.error(first.loc, "#line directive requires a simple digit sequence");
            return;
        }
        let value: u64 = first.text.parse().unwrap_or(u64::MAX);
        if value == 0 || value > 2147483647 {
            self.diags.push(Diag::warning(first.loc, "#line directive requires a positive integer argument no larger than 2147483647"));
        }
        let mut new_name = None;
        if let Some(f) = toks.get(1) {
            if f.kind != TokenKind::Str || !f.text.starts_with('"') {
                self.error(f.loc, "invalid filename for #line directive");
                return;
            }
            match expr::decode_escapes(&f.text[1..f.text.len() - 1], false) {
                Ok(units) => new_name = Some(String::from_utf8_lossy(&units.iter().map(|u| *u as u8).collect::<Vec<u8>>()).into_owned()),
                Err(m) => {
                    self.error(f.loc, m);
                    return;
                }
            }
        }
        if let Some(extra) = toks.get(2) {
            self.error(extra.loc, "extra tokens at end of #line directive");
            return;
        }
        self.sources.line_maps.entry(name.loc.file).or_default().push(LineMap { phys: next_phys, line: value.min(2147483647) as u32, name: new_name });
    }

    /// `_Pragma ( string-literal )`: destringized into a pragma.
    fn pragma_operator(&mut self, op: &Token) -> Option<Token> {
        let lp = self.next_raw();
        if !lp.is_punct(Punct::LParen) {
            self.error(op.loc, "_Pragma takes a parenthesized string literal");
            self.unget(lp);
            return None;
        }
        let st = self.next_raw();
        if st.kind != TokenKind::Str || !(st.text.starts_with('"') || st.text.starts_with("L\"")) {
            self.error(op.loc, "_Pragma takes a parenthesized string literal");
            if !st.is_punct(Punct::RParen) {
                // Skip to the closing parenthesis on this line.
                loop {
                    let t = self.next_raw();
                    if t.is_eof() || t.is_punct(Punct::RParen) {
                        break;
                    }
                }
            }
            return None;
        }
        let rp = self.next_raw();
        if !rp.is_punct(Punct::RParen) {
            self.error(op.loc, "missing ')' after _Pragma operand");
            self.unget(rp);
            return None;
        }
        let q = st.text.find('"').unwrap();
        let body = &st.text[q + 1..st.text.len() - 1];
        let mut text = String::new();
        let mut chars = body.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(&n) = chars.peek() {
                    if n == '"' || n == '\\' {
                        text.push(n);
                        chars.next();
                        continue;
                    }
                }
            }
            text.push(c);
        }
        let text = text.trim().to_string();
        if text == "once" {
            if let Some(f) = self.current_file() {
                let p = self.sources.files[f.file as usize].path.clone();
                self.pragma_once.insert(p);
            }
            return None;
        }
        let mut t = Token::new(TokenKind::Pragma, text, op.loc);
        t.bol = true;
        Some(t)
    }

    fn no_extra(&mut self, line: &[Token], skip: usize, what: &str) {
        if let Some(t) = line.get(skip) {
            let loc = t.loc;
            self.error(loc, format!("extra tokens at end of #{} directive", what));
        }
    }

    fn push_cond(&mut self, taken: bool, loc: Loc) {
        self.conds.push(Cond { taken, in_else: false, loc });
        if !taken {
            self.skip_group();
        }
    }

    /// Skips tokens up to the next `#elif`/`#else`/`#endif` of the current
    /// conditional, leaving that directive to be processed.
    fn skip_group(&mut self) {
        let mut depth = 0usize;
        loop {
            let t = match self.input.pop() {
                Some(t) => t,
                None => return,
            };
            if t.kind == TokenKind::Eof {
                self.input.push(t);
                return;
            }
            if t.is_punct(Punct::Hash) && t.bol {
                let name = match self.peek_raw() {
                    Some(n) if !n.bol && n.kind == TokenKind::Ident => n.text.clone(),
                    _ => continue,
                };
                match &*name {
                    "if" | "ifdef" | "ifndef" => depth += 1,
                    "elif" | "elifdef" | "elifndef" | "else" if depth == 0 => {
                        self.directive(t);
                        return;
                    }
                    "endif" => {
                        if depth == 0 {
                            self.directive(t);
                            return;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            }
        }
    }

    fn define(&mut self) {
        let line = self.read_line();
        let Some(name) = line.first() else {
            self.error(self.directive_loc, "macro name missing");
            return;
        };
        if name.kind != TokenKind::Ident {
            self.error(name.loc, "macro name must be an identifier");
            return;
        }
        if &*name.text == "defined" {
            self.error(name.loc, "\"defined\" cannot be used as a macro name");
            return;
        }
        let mut i = 1;
        let mut params = None;
        let mut variadic = false;
        if line.get(1).is_some_and(|t| t.is_punct(Punct::LParen) && !t.space) {
            let mut ps: Vec<Rc<str>> = Vec::new();
            i = 2;
            loop {
                let Some(t) = line.get(i) else {
                    self.error(name.loc, "missing ')' in macro parameter list");
                    return;
                };
                if t.is_punct(Punct::RParen) && ps.is_empty() {
                    i += 1;
                    break;
                }
                if t.is_punct(Punct::Ellipsis) {
                    ps.push("__VA_ARGS__".into());
                    variadic = true;
                    i += 1;
                    if !line.get(i).is_some_and(|t| t.is_punct(Punct::RParen)) {
                        self.error(t.loc, "missing ')' after '...'");
                        return;
                    }
                    i += 1;
                    break;
                }
                if t.kind != TokenKind::Ident {
                    self.error(t.loc, "invalid macro parameter");
                    return;
                }
                if ps.contains(&t.text) {
                    self.error(t.loc, format!("duplicate macro parameter \"{}\"", t.text));
                    return;
                }
                if &*t.text == "__VA_ARGS__" {
                    self.error(t.loc, "__VA_ARGS__ can only appear in the expansion of a C99 variadic macro");
                    return;
                }
                ps.push(t.text.clone());
                i += 1;
                if line.get(i).is_some_and(|t| t.is_punct(Punct::Ellipsis)) {
                    // GNU named variadic parameter `args...`.
                    variadic = true;
                    i += 1;
                    if !line.get(i).is_some_and(|t| t.is_punct(Punct::RParen)) {
                        self.error(t.loc, "missing ')' after '...'");
                        return;
                    }
                    i += 1;
                    break;
                }
                match line.get(i) {
                    Some(t) if t.is_punct(Punct::Comma) => i += 1,
                    Some(t) if t.is_punct(Punct::RParen) => {
                        i += 1;
                        break;
                    }
                    _ => {
                        self.error(name.loc, "expected ',' or ')' in macro parameter list");
                        return;
                    }
                }
            }
            params = Some(ps);
        }
        if params.is_none() {
            if let Some(t) = line.get(1) {
                if !t.space && !t.is_punct(Punct::LParen) {
                    self.diags.push(Diag::warning(t.loc, "ISO C99 requires whitespace after the macro name"));
                }
            }
        }
        if &*name.text == "__VA_ARGS__" || &*name.text == "__VA_OPT__" {
            self.error(name.loc, format!("{} cannot be used as a macro name", name.text));
            return;
        }
        let mut body: Vec<Token> = line[i..].to_vec();
        for (k, t) in body.iter().enumerate() {
            if (t.is_ident("__VA_ARGS__") || t.is_ident("__VA_OPT__")) && !variadic {
                self.error(t.loc, format!("{} can only appear in the expansion of a C99 variadic macro", t.text));
                return;
            }
            if params.is_some() && t.is_punct(Punct::Hash) {
                let ok = body.get(k + 1).is_some_and(|n| {
                    n.kind == TokenKind::Ident
                        && (params.as_ref().unwrap().iter().any(|p| **p == *n.text) || (variadic && (n.is_ident("__VA_ARGS__") || n.is_ident("__VA_OPT__"))))
                });
                if !ok {
                    self.error(t.loc, "'#' is not followed by a macro parameter");
                    return;
                }
            }
        }
        if variadic {
            // __VA_OPT__ must be followed by a balanced parenthesised group
            // and may not nest.
            let mut k = 0;
            while k < body.len() {
                if body[k].is_ident("__VA_OPT__") {
                    if !body.get(k + 1).is_some_and(|t| t.is_punct(Punct::LParen)) {
                        self.error(body[k].loc, "__VA_OPT__ must be followed by '('");
                        return;
                    }
                    let mut depth = 0;
                    let mut j = k + 1;
                    let mut closed = false;
                    while j < body.len() {
                        if body[j].is_punct(Punct::LParen) {
                            depth += 1;
                        } else if body[j].is_punct(Punct::RParen) {
                            depth -= 1;
                            if depth == 0 {
                                closed = true;
                                break;
                            }
                        } else if body[j].is_ident("__VA_OPT__") {
                            self.error(body[j].loc, "__VA_OPT__ may not appear inside __VA_OPT__");
                            return;
                        }
                        j += 1;
                    }
                    if !closed {
                        self.error(body[k].loc, "unterminated __VA_OPT__");
                        return;
                    }
                    k = j;
                }
                k += 1;
            }
        }
        if let Some(first) = body.first_mut() {
            first.space = false;
        }
        for t in &mut body {
            t.bol = false;
        }
        if body.first().is_some_and(|t| t.is_punct(Punct::HashHash)) || body.last().is_some_and(|t| t.is_punct(Punct::HashHash)) {
            self.error(name.loc, "'##' cannot appear at either end of a macro expansion");
            return;
        }
        let m = Macro { name: name.text.clone(), params, variadic, body, builtin: None };
        if let Some(old) = self.macros.get(&*name.text) {
            if !same_definition(old, &m) {
                self.diags.push(Diag::warning(name.loc, format!("\"{}\" redefined with a different replacement list", name.text)));
            }
        }
        self.macros.insert(name.text.clone(), Rc::new(m));
    }

    /// The name after `#include` or `#embed`, whether it stands in `<>`, and what follows it.
    fn file_name(&mut self, directive: &Token, mut line: Vec<Token>) -> Option<(String, bool, Vec<Token>)> {
        if line.first().is_none_or(|t| t.kind != TokenKind::Str) {
            // A macro names the file.
            line = self.expand_list(&line);
            if line.first().is_some_and(|t| t.is_punct(Punct::Lt)) {
                let end = line.iter().position(|t| t.is_punct(Punct::Gt));
                let Some(end) = end else {
                    self.error(directive.loc, "missing terminating '>' character");
                    return None;
                };
                let mut name = String::new();
                for t in &line[1..end] {
                    if t.space && !name.is_empty() {
                        name.push(' ');
                    }
                    name.push_str(&t.text);
                }
                return Some((name, true, line.split_off(end + 1)));
            }
        }
        let spelled = line.first().map_or("", |t| &*t.text);
        let inner = |open: char, close: char| Some(spelled.strip_prefix(open)?.strip_suffix(close)?.to_string());
        let (name, angled) = match (inner('<', '>'), inner('"', '"')) {
            (Some(n), _) => (n, true),
            (_, Some(n)) => (n, false),
            _ => {
                self.error(directive.loc, format!("#{} expects \"FILENAME\" or <FILENAME>", directive.text));
                return None;
            }
        };
        Some((name, angled, line.split_off(1)))
    }

    /// `#embed "file"`: the file's bytes as a list of numbers, as in C23.
    fn embed(&mut self, directive: &Token) {
        let line = self.read_line();
        let Some((name, angled, rest)) = self.file_name(directive, line) else { return };
        let Some((path, _)) = self.find_include(&name, angled, false) else {
            self.error(directive.loc, format!("'{}' file not found", name));
            return;
        };
        let how = match self.embed_parameters(&rest) {
            Ok(h) => h,
            Err((loc, e)) => return self.error(loc, e),
        };
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return self.error(directive.loc, format!("{}: {}", path.display(), e)),
        };
        let picture = how.picture.map(|part| loomcc_picture::convert(&bytes, part));
        let bytes = match picture.or_else(|| Some(loomcc_sound::convert(&bytes, how.sound?))) {
            None => bytes,
            Some(Ok(b)) => b,
            Some(Err(e)) => return self.error(directive.loc, format!("{}: {}", path.display(), e)),
        };
        self.included.push(std::fs::canonicalize(&path).unwrap_or(path));
        let from = how.offset.min(bytes.len());
        let bytes = &bytes[from..bytes.len().min(from.saturating_add(how.limit))];
        let mut out = vec![];
        if bytes.is_empty() {
            out = how.if_empty;
        } else {
            if how.words && bytes.len() % 2 == 1 {
                self.error(directive.loc, format!("'{}' has an odd number of bytes", name));
            }
            let mut spelled: HashMap<u16, Rc<str>> = HashMap::new();
            let mut comma: Token = Token::new(TokenKind::Punct(Punct::Comma), ",", directive.loc);
            comma.expanded = true;
            out.extend(how.prefix);
            for (k, v) in bytes.chunks(1 + how.words as usize).enumerate() {
                if k > 0 {
                    out.push(comma.clone());
                }
                let v = v.iter().rev().fold(0, |n, b| n << 8 | *b as u16);
                let text = spelled.entry(v).or_insert_with(|| v.to_string().into()).clone();
                let mut t = Token::new(TokenKind::Number, "", directive.loc);
                (t.text, t.expanded, t.space) = (text, true, true);
                out.push(t);
            }
            out.extend(how.suffix);
        }
        self.input.extend(out.into_iter().rev());
    }

    fn embed_parameters(&mut self, line: &[Token]) -> Result<Embed, (Loc, String)> {
        let mut how = Embed { limit: usize::MAX, offset: 0, words: false, picture: None, sound: None, prefix: vec![], suffix: vec![], if_empty: vec![] };
        let mut k = 0;
        while k < line.len() {
            let t = &line[k];
            let mut name = t.text.trim_matches('_').to_string();
            k += 1;
            let colon = |k: usize| line.get(k).is_some_and(|t| t.is_punct(Punct::Colon));
            if colon(k) && colon(k + 1) && line.len() > k + 2 {
                name = format!("{}::{}", name, line[k + 2].text.trim_matches('_'));
                k += 3;
            }
            let mut inside = vec![];
            if line.get(k).is_some_and(|t| t.is_punct(Punct::LParen)) {
                let mut depth = 0;
                loop {
                    let Some(t) = line.get(k) else { return Err((t.loc, format!("missing ')' after '{}'", name))) };
                    k += 1;
                    match t.kind {
                        TokenKind::Punct(Punct::LParen) => depth += 1,
                        TokenKind::Punct(Punct::RParen) => depth -= 1,
                        _ => {}
                    }
                    if depth == 0 {
                        break;
                    }
                    inside.push(t.clone());
                }
                inside.remove(0);
            }
            let mut value = |inside: &[Token]| {
                let v = expr::eval(&self.expand_list(inside)).map_err(|e| (t.loc, format!("{}: {}", name, e)))?;
                usize::try_from(v).map_err(|_| (t.loc, format!("'{}' cannot be negative", name)))
            };
            // Of a picture: the bits of a pixel; for maps, the first tile and palette too.
            let mut picture = |most: usize| {
                let given: Vec<&[Token]> = inside.split(|t| t.is_punct(Punct::Comma)).collect();
                if given.len() > most || inside.is_empty() {
                    let usage = if most == 1 { "(BITS)" } else { "(BITS, FIRST_TILE, FIRST_PALETTE)" };
                    return Err((t.loc, format!("'{name}' is written {name}{usage}, with 2, 4 or 8 bits for a pixel")));
                }
                let mut n = [0; 3];
                for (n, tokens) in n.iter_mut().zip(given) {
                    *n = value(tokens)?.min(0xffff) as u16;
                }
                Ok((n[0] as u32, n[1], n[2]))
            };
            match &*name {
                "limit" => how.limit = value(&inside)?,
                "gnu::offset" | "clang::offset" | "loomcc::offset" => how.offset = value(&inside)?,
                "loomcc::words" => how.words = true,
                "loomcc::tiles" => how.picture = Some(Part::Tiles(picture(1)?.0)),
                "loomcc::unique_tiles" => how.picture = Some(Part::UniqueTiles(picture(1)?.0)),
                "loomcc::palette" => how.picture = Some(Part::Palette(picture(1)?.0)),
                "loomcc::map" => how.picture = picture(3).map(|(b, t, p)| Some(Part::Map(b, t, p)))?,
                "loomcc::screens" => how.picture = picture(3).map(|(b, t, p)| Some(Part::Screens(b, t, p)))?,
                "loomcc::sounds" => how.sound = Some(loomcc_sound::Part::Sounds),
                "loomcc::song" => how.sound = Some(loomcc_sound::Part::Song),
                "loomcc::mode7" => how.picture = Some(Part::Mode7),
                "prefix" => how.prefix = inside,
                "suffix" => how.suffix = inside,
                "if_empty" => how.if_empty = inside,
                _ => return Err((t.loc, format!("unknown parameter '{}' of #embed", name))),
            }
        }
        how.words |= how.picture.is_some_and(Part::words);
        Ok(how)
    }

    /// What `__has_embed(...)` is: 0 not found, 1 found, 2 empty.
    fn has_embed(&mut self, inside: &[Token]) -> u32 {
        let before = self.diags.len();
        let nowhere = Token::new(TokenKind::Ident, "embed", self.directive_loc);
        let named = self.file_name(&nowhere, inside.to_vec());
        let found = named.and_then(|(n, a, rest)| Some((self.find_include(&n, a, false)?.0, self.embed_parameters(&rest).ok()?)));
        self.diags.truncate(before);
        let Some((path, how)) = found else { return 0 };
        let size = std::fs::metadata(path).map_or(0, |m| m.len() as usize);
        1 + (size.saturating_sub(how.offset).min(how.limit) == 0) as u32
    }

    fn include(&mut self, directive: &Token) {
        let line = self.read_line();
        let Some((name, angled, rest)) = self.file_name(directive, line) else { return };
        if let Some(t) = rest.first() {
            self.error(t.loc, "extra tokens at end of #include directive");
        }
        let next = &*directive.text == "include_next";
        let Some((path, search_index)) = self.find_include(&name, angled, next) else {
            self.error(directive.loc, format!("'{}' file not found", name));
            return;
        };
        let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if self.pragma_once.contains(&canon) || self.pragma_once.contains(&path) {
            return;
        }
        if let Some(g) = self.guards.get(&canon) {
            if self.macros.contains_key(&**g) {
                return;
            }
        }
        if self.files.len() > 200 {
            self.error(directive.loc, "#include nested too deeply");
            return;
        }
        let on_disk = || read_source(&path);
        let text = match self.opts.virtual_files.get(&path).map_or_else(on_disk, |t| Ok(t.to_string())) {
            Ok(t) => t,
            Err(e) => {
                self.error(directive.loc, format!("{}: {}", path.display(), e));
                return;
            }
        };
        let display = path.display().to_string();
        let file = self.sources.add(canon.clone(), display, text.clone());
        self.included.push(canon);
        let mut toks = lex::tokenize(&text, file, &mut self.diags);
        // Replace the final Eof with the end-of-include marker.
        let last = toks.last_mut().unwrap();
        last.text = END_OF_INCLUDE.into();
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
        self.files.push(FileCtx { file, dir, search_index, cond_depth: self.conds.len(), guard_state: GuardState::Start });
        self.push_tokens(toks);
    }

    fn search_dirs(&self, angled: bool) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if angled {
            dirs.extend(self.opts.implementation_dirs.iter().cloned());
        }
        if !angled {
            dirs.extend(self.opts.quote_dirs.iter().cloned());
        }
        dirs.extend(self.opts.include_dirs.iter().cloned());
        dirs.extend(self.opts.system_dirs.iter().cloned());
        dirs
    }

    fn is_file(&self, p: &Path) -> bool {
        self.opts.virtual_files.contains_key(p) || p.is_file()
    }

    fn find_include(&self, name: &str, angled: bool, next: bool) -> Option<(PathBuf, Option<usize>)> {
        let p = Path::new(name);
        if p.is_absolute() {
            return p.is_file().then(|| (p.to_path_buf(), None));
        }
        let dirs = self.search_dirs(angled);
        let mut start = 0;
        if next {
            if let Some(Some(i)) = self.current_file().map(|f| f.search_index) {
                start = i + 1;
            }
        } else if !angled {
            if let Some(f) = self.current_file() {
                let cand = f.dir.join(name);
                if self.is_file(&cand) {
                    return Some((cand, None));
                }
            }
        }
        for (i, d) in dirs.iter().enumerate().skip(start) {
            let cand = d.join(name);
            if self.is_file(&cand) {
                return Some((cand, Some(i)));
            }
        }
        None
    }

    fn eval_if(&mut self, line: &[Token], directive: &Token) -> bool {
        // Replace `defined X`, `defined(X)` and `__has_include(...)` before
        // expansion.
        let pre = self.replace_defined(line);
        let expanded = self.expand_list(&pre);
        // `defined` produced by expansion (undefined behaviour, but clang
        // evaluates it).
        let expanded = self.replace_defined(&expanded);
        match expr::eval(&expanded) {
            Ok(v) => v != 0,
            Err(e) => {
                self.error(directive.loc, format!("#{}: {}", directive.text, e));
                false
            }
        }
    }

    fn replace_defined(&mut self, line: &[Token]) -> Vec<Token> {
        let mut out = Vec::new();
        let mut i = 0;
        let one = |t: &Token, v: bool| {
            let mut n = Token::new(TokenKind::Number, if v { "1" } else { "0" }, t.loc);
            n.space = t.space;
            n
        };
        while i < line.len() {
            let t = &line[i];
            if t.is_ident("defined") {
                if line.get(i + 1).is_some_and(|n| n.kind == TokenKind::Ident) {
                    let v = self.is_defined(&line[i + 1].text);
                    out.push(one(t, v));
                    i += 2;
                    continue;
                }
                if line.get(i + 1).is_some_and(|n| n.is_punct(Punct::LParen))
                    && line.get(i + 2).is_some_and(|n| n.kind == TokenKind::Ident)
                    && line.get(i + 3).is_some_and(|n| n.is_punct(Punct::RParen))
                {
                    let v = self.is_defined(&line[i + 2].text);
                    out.push(one(t, v));
                    i += 4;
                    continue;
                }
                self.error(t.loc, "operator \"defined\" requires an identifier");
                i += 1;
                continue;
            }
            if (t.is_ident("__has_include") || t.is_ident("__has_include_next")) && line.get(i + 1).is_some_and(|n| n.is_punct(Punct::LParen)) {
                // Collect up to the matching ')'.
                let mut j = i + 2;
                let mut spelled = String::new();
                let mut operand = Vec::new();
                while j < line.len() && !line[j].is_punct(Punct::RParen) {
                    spelled.push_str(&line[j].text);
                    operand.push(line[j].clone());
                    j += 1;
                }
                if !(spelled.starts_with('<') || spelled.starts_with('"')) {
                    // A macro that names the header.
                    let e = self.expand_list(&operand);
                    spelled = e.iter().map(|t| t.text.to_string()).collect();
                }
                let found = if spelled.starts_with('<') && spelled.ends_with('>') {
                    self.find_include(&spelled[1..spelled.len() - 1], true, false).is_some()
                } else if spelled.starts_with('"') && spelled.ends_with('"') && spelled.len() >= 2 {
                    self.find_include(&spelled[1..spelled.len() - 1], false, false).is_some()
                } else {
                    false
                };
                out.push(one(t, found));
                i = j + 1;
                continue;
            }
            if t.is_ident("__has_embed") && line.get(i + 1).is_some_and(|n| n.is_punct(Punct::LParen)) {
                let mut depth = 0;
                let end = line[i + 1..].iter().position(|t| {
                    depth += t.is_punct(Punct::LParen) as i32 - t.is_punct(Punct::RParen) as i32;
                    depth == 0
                });
                let Some(end) = end else {
                    self.error(t.loc, "missing ')' after '__has_embed'");
                    break;
                };
                let v = self.has_embed(&line[i + 2..i + 1 + end]);
                let mut n = one(t, true);
                n.text = v.to_string().into();
                out.push(n);
                i += end + 2;
                continue;
            }
            if (t.is_ident("__has_attribute")
                || t.is_ident("__has_builtin")
                || t.is_ident("__has_feature")
                || t.is_ident("__has_extension")
                || t.is_ident("__has_c_attribute")
                || t.is_ident("__has_declspec_attribute"))
                && line.get(i + 1).is_some_and(|n| n.is_punct(Punct::LParen))
            {
                let mut j = i + 2;
                let mut depth = 0;
                while j < line.len() {
                    if line[j].is_punct(Punct::LParen) {
                        depth += 1;
                    } else if line[j].is_punct(Punct::RParen) {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    j += 1;
                }
                out.push(one(t, false));
                i = j + 1;
                continue;
            }
            out.push(t.clone());
            i += 1;
        }
        out
    }
}

/// Reads a source file. It need not be UTF-8: a byte that is not part of any
/// valid sequence (Latin-1 text, say) becomes a private character that stands
/// for it, see `source_byte`.
pub fn read_source(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().map(|&b| char::from_u32(RAW_BYTES + b as u32).unwrap()));
    }
    Ok(out)
}

/// The last plane of private characters, which no text has.
const RAW_BYTES: u32 = 0x10_ff00;

/// The byte that `c` stands for, if it is one of `read_source`'s.
pub fn source_byte(c: char) -> Option<u8> {
    (c as u32).checked_sub(RAW_BYTES).filter(|b| (0x80..=0xff).contains(b)).map(|b| b as u8)
}

/// Source text as the bytes it was read from.
pub fn source_bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match source_byte(c) {
            Some(b) => out.push(b),
            None => out.extend(c.encode_utf8(&mut [0u8; 4]).bytes()),
        }
    }
    out
}

/// An element of a replacement being built.
enum Item {
    Token(Token),
    /// What an empty argument leaves for `##`.
    Placemarker {
        space: bool,
    },
    Paste,
}

/// The tokens of a finished replacement, and whether a space follows them.
/// The space before a placemarker goes to the next token.
fn without_placemarkers(items: Vec<Item>) -> (Vec<Token>, bool) {
    let mut out = Vec::new();
    let mut pending = false;
    for item in items {
        match item {
            Item::Token(mut t) => {
                t.space |= std::mem::take(&mut pending);
                out.push(t);
            }
            Item::Placemarker { space } => pending |= space,
            Item::Paste => {}
        }
    }
    (out, pending)
}

fn same_definition(a: &Macro, b: &Macro) -> bool {
    a.params == b.params
        && a.variadic == b.variadic
        && a.body.len() == b.body.len()
        && a.body.iter().zip(&b.body).enumerate().all(|(i, (x, y))| x.text == y.text && x.kind == y.kind && (i == 0 || x.space == y.space))
}

fn line_text(line: &[Token]) -> String {
    let mut s = String::new();
    for (i, t) in line.iter().enumerate() {
        if i > 0 && t.space {
            s.push(' ');
        }
        s.push_str(&t.text);
    }
    s
}

/// `#` applied to an argument: the spelling with inner whitespace collapsed
/// to one space, `"` and `\` escaped inside string and character literals.
pub fn stringize(arg: &[Token]) -> String {
    let mut s = String::from("\"");
    for (i, t) in arg.iter().enumerate() {
        if i > 0 && (t.space || t.bol) {
            s.push(' ');
        }
        if matches!(t.kind, TokenKind::Str | TokenKind::Char) {
            for c in t.text.chars() {
                if c == '"' || c == '\\' {
                    s.push('\\');
                }
                s.push(c);
            }
        } else {
            s.push_str(&t.text);
        }
    }
    s.push('"');
    s
}

fn quote_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests;
