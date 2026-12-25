//! Source text to sections.

use crate::expr::{binary, hide, is_name, is_name_start, split_size, tokens, unary, whole, Expr, Reader, Size, Tok, Un};
use crate::op::{self, Mode};
use crate::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

/// Where included files come from.
pub trait Files {
    /// The file `name` as named in `from`: its path and content.
    fn read(&self, name: &str, from: &str) -> Result<(String, Vec<u8>), String>;
}

#[derive(Clone, Debug)]
struct Line {
    at: At,
    text: Rc<str>,
}

#[derive(Clone, Debug)]
struct Macro {
    args: Vec<String>,
    body: Rc<[Line]>,
}

#[derive(Clone, Debug, Default)]
struct Struct {
    size: u32,
    members: Vec<(String, u32, u32)>,
}

type Res<T> = Result<T, String>;

pub struct Assembler<'a> {
    files: &'a dyn Files,
    object: Object,
    errors: Vec<Error>,
    at: At,
    macros: HashMap<String, Macro>,
    structs: HashMap<String, Struct>,
    /// The section being filled, if any.
    current: Option<usize>,
    /// `current` was not opened by `.section`: its code is in none.
    loose: bool,
    /// The last `.org`, for code in no section.
    /// Where the next section starts if it is `force` or `semifree`: at the last
    /// `.org`, behind all the sections since then.
    org: u32,
    has_org: bool,
    bank: u32,
    base: u32,
    /// Bytes in A, and in X and Y.
    accu: u8,
    index: u8,
    /// Bytes that an address has at least, unless it says another size.
    address: u8,
    /// The last ordinary label, for `@name`.
    parent: String,
    /// Anonymous labels: how many of `+`, `++`, `-` and so on there were.
    anonymous: HashMap<String, u32>,
    expansions: u32,
    depth: u32,
    /// In a `.struct`: the members so far.
    building: Option<(String, Struct)>,
    /// Between `.endasm` and `.asm`.
    skipping: bool,
    comment: bool,
    part: Option<Part>,
    /// Of the file that is assembled, as it was asked for: `{WLA_FILENAME}`.
    name: String,
    slot_size: u32,
    /// The byte of the header with the speed and the map.
    mode: u8,
}

/// A block of the header, whose lines are not directives.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Map,
    Header,
    Native,
    Emulation,
}

/// What opens and closes a block of lines.
const BLOCKS: [(&[&str], &[&str]); 4] = [
    (&[".if", ".ifdef", ".ifndef", ".ifdefm", ".ifndefm", ".ifeq", ".ifneq", ".ifgr", ".ifgreq", ".ifle", ".ifleeq", ".ifexists"], &[".endif"]),
    (&[".rept", ".repeat"], &[".endr"]),
    (&[".macro"], &[".endm"]),
    (&[".while"], &[".endw"]),
];

/// The directive a line starts with, in lower case.
fn directive(text: &str) -> Option<String> {
    let t = text.trim_start();
    let word: String = t.chars().take_while(|c| is_name(*c)).collect();
    (word.starts_with('.') && word.len() > 1).then(|| word.to_ascii_lowercase())
}

impl<'a> Assembler<'a> {
    pub fn new(files: &'a dyn Files) -> Assembler<'a> {
        Assembler {
            files,
            object: Object::default(),
            errors: vec![],
            at: At { file: "".into(), line: 0 },
            macros: HashMap::new(),
            structs: HashMap::new(),
            current: None,
            loose: false,
            org: 0,
            has_org: false,
            bank: 0,
            base: 0,
            accu: 1,
            index: 1,
            address: 1,
            parent: String::new(),
            anonymous: HashMap::new(),
            expansions: 0,
            depth: 0,
            building: None,
            skipping: false,
            comment: false,
            part: None,
            name: String::new(),
            slot_size: 0,
            mode: 0,
        }
    }

    /// Defines a name before the file is read.
    pub fn define(&mut self, name: &str, value: i64) {
        self.object.defines.insert(name.into(), Expr::Num(value as f64));
    }

    /// What `{WLA_FILENAME}` is, if not the path given to [`Self::assemble`].
    pub fn name(&mut self, name: &str) {
        self.name = name.into();
    }

    pub fn assemble(mut self, file: &str, text: &[u8]) -> Result<Object, Vec<Error>> {
        self.at = At { file: file.into(), line: 1 };
        if self.name.is_empty() {
            self.name = file.into();
        }
        let lines = self.lines(file, text);
        self.run(&lines);
        self.close_loose();
        if let Some(s) = self.current {
            let name = self.object.sections[s].name.clone();
            self.error(format!("section {name:?} has no .ends"));
        }
        match self.errors.is_empty() {
            true => Ok(self.object),
            false => Err(self.errors),
        }
    }

    fn error(&mut self, text: String) {
        if self.errors.len() < 50 {
            self.errors.push(Error { at: Some(self.at.clone()), text, section: None });
        }
    }

    /// The lines of a file, without comments.
    fn lines(&mut self, file: &str, text: &[u8]) -> Vec<Line> {
        let file: Rc<str> = file.into();
        let text: String = text.iter().map(|b| *b as char).collect();
        let mut out = vec![];
        for (n, l) in text.lines().enumerate() {
            let mut kept = String::with_capacity(l.len());
            let c: Vec<char> = l.chars().collect();
            let (mut k, mut quoted) = (0, false);
            while k < c.len() {
                let two = (c[k], c.get(k + 1).copied().unwrap_or(' '));
                if self.comment {
                    if two == ('*', '/') {
                        self.comment = false;
                        k += 1;
                    }
                } else if two == ('/', '*') && !quoted {
                    self.comment = true;
                    k += 1;
                } else if c[k] == '\'' && c.get(k + 2) == Some(&'\'') && !quoted {
                    kept.extend(&c[k..k + 2]);
                    k += 2;
                    kept.push('\'');
                } else if (c[k] == ';' || two == ('/', '/')) && !quoted {
                    break;
                } else {
                    // (An escaped quote does not end the string.)
                    if c[k] == '"' && (k == 0 || c[k - 1] != '\\') {
                        quoted = !quoted;
                    }
                    kept.push(c[k]);
                }
                k += 1;
            }
            let kept = kept.trim_end();
            if !kept.is_empty() {
                out.push(Line { at: At { file: file.clone(), line: n as u32 + 1 }, text: kept.into() });
            }
        }
        self.comment = false;
        out
    }

    fn run(&mut self, lines: &[Line]) {
        let mut k = 0;
        while k < lines.len() {
            self.at = lines[k].at.clone();
            let d = directive(&lines[k].text);
            if self.skipping {
                self.skipping = d.as_deref() != Some(".asm");
                k += 1;
                continue;
            }
            let opens = d.as_ref().and_then(|d| BLOCKS.iter().find(|b| b.0.contains(&d.as_str())));
            let Some((_, closes)) = opens else {
                if let Err(e) = self.line(&lines[k].text) {
                    self.error(e);
                }
                k += 1;
                continue;
            };
            let Some(end) = matching(lines, k) else {
                self.error(format!("{} has no {}", d.unwrap(), closes[0]));
                return;
            };
            if let Err(e) = self.block(&d.unwrap(), &lines[k..end]) {
                self.at = lines[k].at.clone();
                self.error(e);
            }
            k = end + 1;
        }
    }

    /// A directive and the lines up to the one that closes it.
    fn block(&mut self, d: &str, lines: &[Line]) -> Res<()> {
        let head = self.put_in(&lines[0].text.trim_start()[d.len()..])?.into_owned();
        match d {
            ".rept" | ".repeat" => {
                let t = tokens(&head)?;
                let mut r = Reader::new(&t);
                let n = self.number(&mut r)?;
                let name = if r.take_word("index") { r.token().map(|t| t.to_string()) } else { None };
                r.end()?;
                for k in 0..n {
                    if let Some(name) = &name {
                        self.object.defines.insert(name.clone(), Expr::Num(k as f64));
                    }
                    self.run(&lines[1..]);
                }
                if let Some(name) = &name {
                    self.object.defines.remove(name);
                }
                Ok(())
            }
            ".macro" => {
                let mut words = head.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty());
                let name = words.next().ok_or("a macro without a name")?;
                let mut args: Vec<String> = words.map(|w| w.to_string()).collect();
                if args.first().is_some_and(|a| a.eq_ignore_ascii_case("args")) {
                    args.remove(0);
                }
                self.macros.insert(name.to_ascii_lowercase(), Macro { args, body: lines[1..].into() });
                Ok(())
            }
            ".while" => {
                for _ in 0..100_000 {
                    let t = tokens(&head)?;
                    if self.number(&mut Reader::new(&t))? == 0 {
                        return Ok(());
                    }
                    self.run(&lines[1..]);
                }
                Err("this .while does not end".into())
            }
            _ => {
                // Conditions: the parts between .if, .elif, .else.
                let mut from = 0;
                let mut depth = 0;
                let mut parts = vec![];
                for (k, l) in lines.iter().enumerate().skip(1) {
                    let Some(w) = directive(&l.text) else { continue };
                    if BLOCKS[0].0.contains(&w.as_str()) {
                        depth += 1;
                    } else if w == ".endif" {
                        depth -= 1;
                    } else if depth == 0 && (w == ".else" || w.starts_with(".elif")) {
                        parts.push((from, k));
                        from = k;
                    }
                }
                parts.push((from, lines.len()));
                for (a, b) in parts {
                    self.at = lines[a].at.clone();
                    let text = lines[a].text.trim_start();
                    let w = directive(text).unwrap();
                    if w == ".else" || self.condition(&w, &text[w.len()..])? {
                        self.run(&lines[a + 1..b]);
                        break;
                    }
                }
                Ok(())
            }
        }
    }

    fn condition(&mut self, word: &str, rest: &str) -> Res<bool> {
        let t = tokens(&self.put_in(rest)?)?;
        let mut r = Reader::new(&t);
        let what = word.trim_start_matches(".elif").trim_start_matches(".if");
        if let Some(yes) = match what {
            "def" => Some(true),
            "ndef" => Some(false),
            _ => None,
        } {
            let Some(Tok::Name(n)) = r.token() else { return Err(format!("{word} wants a name")) };
            return Ok(self.object.defines.contains_key(n) == yes);
        }
        let a = self.number(&mut r)?;
        if what.is_empty() {
            r.end()?;
            return Ok(a != 0);
        }
        r.take(",");
        let b = self.number(&mut r)?;
        r.end()?;
        Ok(match what {
            "eq" => a == b,
            "neq" => a != b,
            "gr" => a > b,
            "greq" => a >= b,
            "le" => a < b,
            "leeq" => a <= b,
            _ => return Err(format!("{word} is not known")),
        })
    }

    /// The value of an expression, if everything in it is known now.
    fn known(&self, e: &Expr) -> Res<Option<i64>> {
        Ok(self.known_at(e, 0)?.map(whole))
    }

    fn known_at(&self, e: &Expr, depth: u32) -> Res<Option<f64>> {
        if depth > 200 {
            return Err("a definition that needs itself".into());
        }
        Ok(match e {
            Expr::Num(n) => Some(*n),
            // One character is its code.
            Expr::Str(s) if s.chars().count() == 1 => s.chars().next().map(|c| c as u32 as f64),
            Expr::Str(_) => return Err("a string is not a number".into()),
            Expr::Name(n) => match self.object.defines.get(n) {
                Some(e) => self.known_at(e, depth + 1)?,
                None => None,
            },
            Expr::Call(..) => match self.expand(e)? {
                Some(e) => self.known_at(&e, depth + 1)?,
                None => None,
            },
            Expr::Un(op, a) => self.known_at(a, depth + 1)?.map(|x| unary(*op, x)),
            Expr::Bin(op, a, b) => match (self.known_at(a, depth + 1)?, self.known_at(b, depth + 1)?) {
                (Some(x), Some(y)) => Some(binary(*op, x, y)?),
                _ => None,
            },
        })
    }

    /// A call of a function as what it stands for.
    fn expand(&self, e: &Expr) -> Res<Option<Expr>> {
        let Expr::Call(name, args) = e else { return Ok(None) };
        call(&self.object.functions, name, args).map(Some)
    }

    fn number(&self, r: &mut Reader) -> Res<i64> {
        let e = r.expr()?;
        self.known(&e)?.ok_or_else(|| match unknown(&e, &self.object.defines) {
            Some(n) => format!("{n} is not known here"),
            None => "a number that is known here is needed".into(),
        })
    }

    fn line(&mut self, text: &str) -> Res<()> {
        self.depth += 1;
        let r = if self.depth > 100 { Err("macros go too deep".into()) } else { self.line_at(text) };
        self.depth -= 1;
        r
    }

    fn line_at(&mut self, text: &str) -> Res<()> {
        let text = &*self.put_in(text)?;
        if let Some(p) = self.part.filter(|_| !directive(text).is_some_and(|d| d == ".include")) {
            return self.part_line(p, text);
        }
        let mut rest = text.trim_start();
        let margin = rest.len() == text.len();
        // A star starts a comment.
        if text.starts_with('*') {
            return Ok(());
        }
        // `+`, `--` or `__`: anonymous labels.
        if let Some(c) = rest.chars().next().filter(|c| matches!(c, '+' | '-')) {
            let n = rest.chars().take_while(|x| *x == c).count();
            let after = &rest[n..];
            if after.is_empty() || after.starts_with([' ', '\t', ':']) {
                let seen = self.anonymous.entry(rest[..n].into()).or_default();
                *seen += 1;
                let name = format!("{}#{seen}", &rest[..n]);
                self.label(name)?;
                rest = after.trim_start_matches(':').trim_start();
            }
        }
        // `name:`, or a name in the first column that nothing else explains.
        while rest.starts_with(is_name_start) {
            let n = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            let word = &rest[..n];
            let after = &rest[n..];
            let colon = after.starts_with(':') && !word.starts_with('.');
            // (Or with an instruction behind it.)
            let more = after.trim_start();
            let next = &more[..more.find(|c| !is_name(c)).unwrap_or(more.len())];
            let lone = (margin || word.starts_with('_'))
                && (more.is_empty() || self.means(next) || next.starts_with('.'))
                && !word.starts_with('.')
                && !self.means(word)
                && !self.variables();
            if !colon && !lone {
                break;
            }
            if self.variables() {
                self.variable(word, "")?;
            } else if word == "__" {
                let seen = self.anonymous.entry("__".into()).or_default();
                *seen += 1;
                let name = format!("__#{seen}");
                self.label(name)?;
            } else {
                let name = self.scoped(word);
                if !word.starts_with(['@', '_']) {
                    self.parent = word.into();
                }
                self.label(name)?;
            }
            rest = after.trim_start_matches(':').trim_start();
        }
        if rest.is_empty() {
            return Ok(());
        }
        let n = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        let (word, after) = (rest[..n].to_string(), rest[n..].trim());
        if word.is_empty() {
            return Err(format!("{rest:?} is not understood"));
        }
        let lower = word.to_ascii_lowercase();
        if lower.starts_with('.') {
            return self.directive(&lower, after);
        }
        if self.variables() {
            return self.variable(&word, after);
        }
        // `name = value`
        if after.starts_with('=') && !after.starts_with("==") {
            return self.redefine(&word, &after[1..]);
        }
        if let Some(m) = self.macros.get(&lower).cloned() {
            return self.expand_macro(&m, after);
        }
        let (name, size) = split_size(&lower);
        if op::exists(name) {
            return self.instruction(name, size, after);
        }
        Err(format!("{word} is neither an instruction nor a macro"))
    }

    /// `{NAME}` in a name or a string: what NAME is defined as.
    fn put_in<'t>(&self, text: &'t str) -> Res<Cow<'t, str>> {
        if !text.contains('{') {
            return Ok(text.into());
        }
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, name, after)) = rest.split_once('{').and_then(|(b, r)| r.split_once('}').map(|(n, a)| (b, n, a))) {
            out.push_str(before);
            match self.object.defines.get(name) {
                _ if name == "WLA_FILENAME" => out.push_str(&hide(&self.name)),
                Some(Expr::Str(s)) => out.push_str(&hide(s)),
                Some(e) => out.push_str(&self.known(e)?.ok_or(format!("{name} is not known here"))?.to_string()),
                None => return Err(format!("{name} is not defined")),
            }
            rest = after;
        }
        Ok((out + rest).into())
    }

    fn means(&self, word: &str) -> bool {
        let w = word.to_ascii_lowercase();
        op::exists(split_size(&w).0) || self.macros.contains_key(&w)
    }

    /// Is this a place for variables or members?
    fn variables(&self) -> bool {
        self.building.is_some() || self.current.is_some_and(|s| self.object.sections[s].kind == Kind::Ram)
    }

    /// The full name of `@name`.
    fn scoped(&self, name: &str) -> String {
        match name.starts_with('@') {
            true => format!("{}{name}", self.parent),
            false => name.into(),
        }
    }

    fn label(&mut self, name: String) -> Res<()> {
        let s = self.section()?;
        let at = s.size;
        // Names with `_` are the section's own, and so are those below.
        if name.starts_with('_') || name.contains(['#', '@']) {
            if s.locals.insert(name.clone(), at).is_some() {
                return Err(format!("there are two labels {name} here"));
            }
        } else {
            s.labels.push((name, at));
        }
        Ok(())
    }

    /// The section to fill. Code in none gets one of its own: anywhere in the
    /// bank, or where `.org` says.
    fn section(&mut self) -> Res<&mut Section> {
        if self.current.is_none() {
            let mut s = self.new_section(format!("{} line {}", self.at.file, self.at.line), false);
            s.keep = true;
            if self.has_org {
                (s.kind, s.fixed, s.org) = (Kind::Force, true, self.org);
            }
            self.object.sections.push(s);
            self.current = Some(self.object.sections.len() - 1);
            self.loose = true;
        }
        Ok(&mut self.object.sections[self.current.unwrap()])
    }

    fn close_loose(&mut self) {
        if std::mem::take(&mut self.loose) {
            self.close();
        }
    }

    fn close(&mut self) -> Option<usize> {
        let k = self.current.take()?;
        self.org += self.object.sections[k].size;
        Some(k)
    }

    fn new_section(&self, name: String, ram: bool) -> Section {
        Section {
            name,
            kind: if ram { Kind::Ram } else { Kind::Free },
            bank: if ram { 0 } else { self.bank },
            slot: None,
            org: 0,
            absolute: false,
            fixed: false,
            align: 1,
            priority: 0,
            keep: false,
            append_to: None,
            base: if ram { 0 } else { self.base },
            bytes: vec![],
            size: 0,
            labels: vec![],
            locals: HashMap::new(),
            fixups: vec![],
            instructions: vec![],
            at: self.at.clone(),
        }
    }

    fn emit(&mut self, bytes: &[u8]) -> Res<()> {
        let s = self.section()?;
        if s.kind == Kind::Ram {
            return Err("data in a RAM section".into());
        }
        s.bytes.extend(bytes);
        s.size += bytes.len() as u32;
        Ok(())
    }

    /// Makes the names in an expression mean the same from anywhere.
    fn settle(&mut self, e: Expr) -> Res<Expr> {
        Ok(match e {
            Expr::Name(n) if n.starts_with('@') && !self.object.defines.contains_key(&n) => Expr::Name(self.scoped(&n)),
            // The last and the next `__`.
            Expr::Name(n) if matches!(n.as_str(), "_b" | "_f") && !self.object.defines.contains_key(&n) => {
                let seen = self.anonymous.get("__").copied().unwrap_or(0);
                Expr::Name(format!("__#{}", seen + (n == "_f") as u32))
            }
            Expr::Name(n) => match self.object.defines.get(&n).cloned() {
                // (A later .redefine must not change this one.)
                Some(d) => self.settle(d)?,
                None => Expr::Name(n),
            },
            Expr::Call(..) => {
                let e = self.expand(&e)?.unwrap();
                self.settle(e)?
            }
            Expr::Un(op, a) => Expr::Un(op, Box::new(self.settle(*a)?)),
            Expr::Bin(op, a, b) => Expr::Bin(op, Box::new(self.settle(*a)?), Box::new(self.settle(*b)?)),
            e => e,
        })
    }

    fn value(&mut self, kind: Field, e: Expr) -> Res<()> {
        let v = self.known(&e)?;
        if let Some(v) = v.filter(|_| !matches!(kind, Field::Rel8 | Field::Rel16)) {
            let n = kind.size();
            let most = 1i64 << (8 * n);
            if v >= most || v < -most / 2 {
                return Err(format!("{v} does not fit in {n} byte{}", if n == 1 { "" } else { "s" }));
            }
            return self.emit(&v.to_le_bytes()[..n as usize]);
        }
        let expr = self.settle(e)?;
        let at = self.at.clone();
        let s = self.section()?;
        s.fixups.push(Fixup { offset: s.size, kind, expr, at });
        self.emit(&[0; 3][..kind.size() as usize])
    }

    fn redefine(&mut self, name: &str, text: &str) -> Res<()> {
        let t = tokens(text)?;
        if t.is_empty() {
            self.object.defines.insert(name.into(), Expr::Num(0.0));
            return Ok(());
        }
        let mut r = Reader::new(&t);
        r.take("=");
        let e = r.expr()?;
        r.end()?;
        let e = match &e {
            Expr::Str(_) => e,
            _ => match self.known_at(&e, 0)? {
                Some(v) => Expr::Num(v),
                None => self.settle(e)?,
            },
        };
        self.object.defines.insert(name.into(), e);
        Ok(())
    }

    fn expand_macro(&mut self, m: &Macro, args: &str) -> Res<()> {
        let args = args.strip_prefix('(').and_then(|a| a.strip_suffix(')')).filter(|a| !a.contains(['(', ')'])).unwrap_or(args);
        let args = split_args(args);
        self.expansions += 1;
        let count = self.expansions;
        let arg = |name: &str| -> Option<String> {
            if let Ok(n) = name.parse::<usize>() {
                return Some(args.get(n.checked_sub(1)?).cloned().unwrap_or_default());
            }
            m.args.iter().position(|a| a == name).map(|k| args.get(k).cloned().unwrap_or_default())
        };
        let lines: Vec<Line> = m
            .body
            .iter()
            .map(|l| {
                let c: Vec<char> = l.text.chars().collect();
                let mut out = String::new();
                let mut k = 0;
                while k < c.len() {
                    let slash = c[k] == '\\';
                    if slash && c.get(k + 1) == Some(&'@') {
                        out.push_str(&count.to_string());
                        k += 2;
                        continue;
                    }
                    let from = k + slash as usize;
                    // A word: an argument by its number or name.
                    let starts = c.get(from).is_some_and(|x| if slash { x.is_ascii_alphanumeric() || *x == '_' } else { is_name_start(*x) });
                    if starts {
                        let digits = c[from].is_ascii_digit();
                        let n = c[from..].iter().take_while(|x| if digits { x.is_ascii_digit() } else { x.is_ascii_alphanumeric() || **x == '_' }).count();
                        // (All that is stuck to a word without `\\` is one.)
                        let n = if slash { n } else { c[from..].iter().take_while(|x| is_name(**x)).count() };
                        let word: String = c[from..from + n].iter().collect();
                        match arg(&word) {
                            Some(a) if slash || !word.starts_with(|x: char| x.is_ascii_digit()) => out.push_str(&a),
                            _ if word.eq_ignore_ascii_case("nargs") => out.push_str(&args.len().to_string()),
                            _ => out.extend(&c[k..from + n]),
                        }
                        k = from + n;
                    } else {
                        out.push(c[k]);
                        k += 1;
                    }
                }
                Line { at: self.at.clone(), text: out.into() }
            })
            .collect();
        let at = self.at.clone();
        self.run(&lines);
        self.at = at;
        Ok(())
    }

    fn include(&mut self, name: &str) -> Res<(String, Vec<u8>)> {
        self.files.read(name, &self.at.file)
    }

    fn directive(&mut self, d: &str, rest: &str) -> Res<()> {
        // `.name = value` does not exist, but `.define name value` has text.
        if matches!(d, ".define" | ".def" | ".equ" | ".redefine" | ".redef") {
            let n = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
            if n == 0 {
                return Err(format!("{d} wants a name"));
            }
            return self.redefine(&rest[..n], &rest[n..]);
        }
        if d == ".function" {
            let t = tokens(rest)?;
            let mut r = Reader::new(&t);
            let Expr::Call(name, args) = r.expr()? else { return Err("expected a name and its arguments".into()) };
            let args = args.into_iter().map(|a| if let Expr::Name(n) = a { Ok(n) } else { Err("arguments are names".to_string()) });
            let args = args.collect::<Res<Vec<_>>>()?;
            let body = r.expr()?;
            self.object.functions.insert(name, (args, body));
            return r.end();
        }
        let t = tokens(rest)?;
        let mut r = Reader::new(&t);
        if self.building.is_some() && !d.starts_with(".end") {
            return self.reserve(None, d.trim_start_matches('.'), &mut r);
        }
        match d {
            ".include" => {
                let name = self.text(&mut r)?;
                r.end()?;
                let (path, text) = self.include(&name)?;
                let at = self.at.clone();
                let lines = self.lines(&path, &text);
                self.depth += 1;
                if self.depth > 60 {
                    return Err("files include each other".into());
                }
                self.run(&lines);
                self.depth -= 1;
                self.at = at;
                return Ok(());
            }
            ".incbin" => {
                let name = self.text(&mut r)?;
                let (_, mut bytes) = self.include(&name)?;
                while let Some(w) = r.word() {
                    let n = self.number(&mut r)?;
                    let n = usize::try_from(n).map_err(|_| "a negative number of bytes")?;
                    match w.as_str() {
                        "skip" => bytes = bytes.get(n..).ok_or("the file is shorter")?.to_vec(),
                        "read" => bytes = bytes.get(..n).ok_or("the file is shorter")?.to_vec(),
                        _ => return Err(format!("{w} is not known here")),
                    }
                }
                self.emit(&bytes)?;
            }
            ".db" | ".byt" | ".byte" | ".dw" | ".word" | ".dl" | ".long" | ".dd" => {
                let kind = match d {
                    ".dw" | ".word" => Field::Word,
                    ".dl" | ".long" => Field::Long,
                    _ => Field::Byte,
                };
                loop {
                    let e = r.expr()?;
                    let e = match &e {
                        Expr::Name(n) => match self.object.defines.get(n) {
                            Some(s @ Expr::Str(_)) => s.clone(),
                            _ => e,
                        },
                        _ => e,
                    };
                    match e {
                        Expr::Str(s) if kind == Field::Byte => self.emit(&s.chars().map(|c| c as u8).collect::<Vec<_>>())?,
                        e => self.value(kind, e)?,
                    }
                    if !r.more() {
                        break;
                    }
                }
            }
            ".dsb" | ".ds" | ".dsw" | ".dsl" => {
                let n = self.number(&mut r)?;
                let e = if r.more() { r.expr()? } else { Expr::Num(0.0) };
                let kind = match d {
                    ".dsw" => Field::Word,
                    ".dsl" => Field::Long,
                    _ => Field::Byte,
                };
                for _ in 0..n {
                    self.value(kind, e.clone())?;
                }
            }
            ".section" | ".ramsection" => return self.open(d == ".ramsection", &mut r),
            ".ends" => {
                self.close().ok_or(".ends without a section")?;
            }
            ".struct" => {
                let Some(Tok::Name(n)) = r.token() else { return Err("a structure needs a name".into()) };
                self.building = Some((n.clone(), Struct::default()));
            }
            ".endst" => {
                let (name, s) = self.building.take().ok_or(".endst without .struct")?;
                for (m, at, _) in &s.members {
                    self.object.defines.insert(format!("{name}.{m}"), Expr::Num(*at as f64));
                }
                self.object.defines.insert(format!("_sizeof_{name}"), Expr::Num(s.size as f64));
                self.structs.insert(name, s);
            }
            ".accu" | ".index" => {
                let n = self.number(&mut r)?;
                let bytes = match n {
                    8 | 16 => n as u8 / 8,
                    _ => return Err("8 or 16 bits".into()),
                };
                *(if d == ".accu" { &mut self.accu } else { &mut self.index }) = bytes;
            }
            ".8bit" => self.address = 1,
            ".16bit" => self.address = 2,
            ".24bit" => self.address = 3,
            ".org" => {
                self.close_loose();
                (self.org, self.has_org) = (self.number(&mut r)? as u32, true);
            }
            ".orga" => {
                self.close_loose();
                let map = self.object.map.as_ref();
                let start = map.and_then(|m| *m.slots.get(m.default_slot as usize)?).map_or(0, |s| s.0);
                let at = self.number(&mut r)? as u32;
                (self.org, self.has_org) = (at.checked_sub(start).ok_or("this address is before the slot")?, true);
            }
            ".bank" => {
                self.close_loose();
                self.bank = self.number(&mut r)? as u32;
                if r.take_word("slot") {
                    self.number(&mut r)?;
                }
            }
            ".base" => {
                self.close_loose();
                self.base = self.number(&mut r)? as u32;
            }
            ".emptyfill" => self.object.fill = self.number(&mut r)? as u8,
            ".undefine" | ".undef" => {
                while let Some(Tok::Name(n)) = r.token() {
                    self.object.defines.remove(n);
                    r.take(",");
                }
                r.at = t.len();
            }
            ".assert" => {
                let e = r.expr()?;
                match self.known(&e)? {
                    Some(0) => return Err("the assertion does not hold".into()),
                    Some(_) => {}
                    None => return Err("an assertion about what is not known here".into()),
                }
            }
            ".fail" => return Err(if rest.is_empty() { ".fail".into() } else { rest.to_string() }),
            ".print" | ".printt" | ".printv" => return Ok(()),
            ".export" => return Ok(()),
            ".lorom" | ".hirom" | ".exhirom" | ".slowrom" | ".fastrom" => return self.part_line(Part::Header, &d[1..]),
            ".asm" => {}
            ".endasm" => self.skipping = true,
            ".memorymap" => {
                self.map();
                self.part = Some(Part::Map);
            }
            ".rombanksize" | ".banksize" => self.map().bank_size = self.number(&mut r)? as u32,
            ".rombanks" => {
                let n = self.number(&mut r)? as u32;
                self.map().banks = n;
            }
            ".snesheader" => self.part = Some(Part::Header),
            ".snesnativevector" => self.part = Some(Part::Native),
            ".snesemuvector" => self.part = Some(Part::Emulation),
            _ => return Err(format!("{d} is not known")),
        }
        r.end()
    }

    fn map(&mut self) -> &mut Map {
        self.object.map.get_or_insert_with(Map::default)
    }

    fn text(&self, r: &mut Reader) -> Res<String> {
        match r.token() {
            Some(Tok::Str(s)) => Ok(s.clone()),
            Some(Tok::Name(n)) => match self.object.defines.get(n) {
                Some(Expr::Str(s)) => Ok(s.clone()),
                _ => Err(format!("{n} is not a string")),
            },
            _ => Err("a string is expected".into()),
        }
    }

    /// A line of the memory map, the header or a vector table.
    fn part_line(&mut self, part: Part, text: &str) -> Res<()> {
        let t = tokens(text)?;
        let mut r = Reader::new(&t);
        let Some(w) = r.word() else { return Err("a name is expected".into()) };
        if w.starts_with(".end") {
            self.part = None;
            return r.end();
        }
        if part == Part::Map {
            match w.as_str() {
                "slotsize" => self.slot_size = self.number(&mut r)? as u32,
                "defaultslot" => self.map().default_slot = self.number(&mut r)? as u32,
                "slot" => {
                    let n = self.number(&mut r)? as usize;
                    r.take_word("start");
                    let start = self.number(&mut r)? as u32;
                    r.take_word("size");
                    let size = if r.done() { self.slot_size } else { self.number(&mut r)? as u32 };
                    if n > 255 {
                        return Err("too many slots".into());
                    }
                    let slots = &mut self.map().slots;
                    slots.resize(slots.len().max(n + 1), None);
                    slots[n] = Some((start, size));
                }
                _ => return Err(format!("{w} is not known in a memory map")),
            }
            return r.end();
        }
        if part != Part::Header {
            let at = match (part, w.as_str()) {
                (Part::Native, "cop") => 0xffe4,
                (Part::Native, "brk") => 0xffe6,
                (Part::Native, "abort") => 0xffe8,
                (Part::Native, "nmi") => 0xffea,
                (Part::Native, "unused") => 0xffec,
                (Part::Native, "irq") => 0xffee,
                (Part::Emulation, "cop") => 0xfff4,
                (Part::Emulation, "unused") => 0xfff6,
                (Part::Emulation, "abort") => 0xfff8,
                (Part::Emulation, "nmi") => 0xfffa,
                (Part::Emulation, "reset") => 0xfffc,
                (Part::Emulation, "irqbrk") => 0xfffe,
                _ => return Err(format!("{w} is not a vector")),
            };
            let e = r.expr()?;
            self.object.header.vectors.push((at, e, self.at.clone()));
            return r.end();
        }
        let h = |o: &mut Object, at: u32, b: &[u8]| o.header.bytes.extend(b.iter().enumerate().map(|(k, b)| (at + k as u32, *b)));
        match w.as_str() {
            "id" | "name" => {
                let s = self.text(&mut r)?;
                let (at, n) = if w == "id" { (0xffb2, 4) } else { (0xffc0, 21) };
                if s.len() > n {
                    return Err(format!("{s:?} is longer than {n} characters"));
                }
                h(&mut self.object, at, format!("{s:n$}").as_bytes());
            }
            "lorom" | "hirom" | "exhirom" | "exlorom" => {
                self.mode |= match w.as_str() {
                    "hirom" => 0x21,
                    "exhirom" => 0x25,
                    "exlorom" => 0x22,
                    _ => 0x20,
                };
                self.object.header.hirom = w.contains("hirom");
                h(&mut self.object, 0xffd5, &[self.mode]);
            }
            "slowrom" | "fastrom" => {
                self.mode |= if w == "fastrom" { 0x30 } else { 0x20 };
                h(&mut self.object, 0xffd5, &[self.mode]);
            }
            _ => {
                let at = match w.as_str() {
                    "cartridgetype" => 0xffd6,
                    "romsize" => 0xffd7,
                    "sramsize" => 0xffd8,
                    "country" => 0xffd9,
                    "licenseecode" => 0xffda,
                    "version" => 0xffdb,
                    _ => return Err(format!("{w} is not known in a header")),
                };
                let v = self.number(&mut r)? as u8;
                h(&mut self.object, at, &[v]);
            }
        }
        r.end()
    }

    /// `.section` and `.ramsection`
    fn open(&mut self, ram: bool, r: &mut Reader) -> Res<()> {
        self.close_loose();
        if self.current.is_some() {
            return Err("this section starts before the last one ends".into());
        }
        let name = match r.token() {
            Some(Tok::Str(s) | Tok::Name(s)) => s.clone(),
            _ => return Err("a section needs a name".into()),
        };
        let mut s = self.new_section(name, ram);
        let mut placed = false;
        while let Some(w) = r.word() {
            match w.as_str() {
                "superfree" if !ram => s.kind = Kind::SuperFree,
                "free" => {}
                "semifree" => s.kind = if ram { Kind::Ram } else { Kind::SemiFree },
                "force" => {
                    s.fixed = true;
                    s.kind = if ram { Kind::Ram } else { Kind::Force };
                }
                "keep" => s.keep = true,
                "returnorg" => {}
                "appendto" => match r.token() {
                    Some(Tok::Str(n) | Tok::Name(n)) => s.append_to = Some(n.clone()),
                    _ => return Err("append to which section?".into()),
                },
                "bank" => s.bank = self.number(r)? as u32,
                "slot" => s.slot = Some(self.number(r)? as u32),
                "base" => s.base = self.number(r)? as u32,
                "org" => (s.org, placed) = (self.number(r)? as u32, true),
                "orga" => {
                    s.org = self.number(r)? as u32;
                    (s.absolute, placed) = (true, true);
                }
                "align" => s.align = (self.number(r)? as u32).max(1),
                "priority" => s.priority = self.number(r)? as i32,
                _ => return Err(format!("{w} is not known for a section")),
            }
        }
        r.end()?;
        if !placed && matches!(s.kind, Kind::Force | Kind::SemiFree) {
            s.org = self.org;
        }
        self.object.sections.push(s);
        self.current = Some(self.object.sections.len() - 1);
        Ok(())
    }

    /// `name dsb 4`, in a RAM section or a structure.
    fn variable(&mut self, name: &str, rest: &str) -> Res<()> {
        let t = tokens(rest)?;
        let mut r = Reader::new(&t);
        let what = match r.word() {
            Some(w) => w,
            None if rest.is_empty() => {
                // A label alone; or `db`, a byte without a name.
                if matches!(name.to_ascii_lowercase().as_str(), "db" | "dw" | "dl") {
                    return self.reserve(None, name, &mut r);
                }
                return self.reserve(Some(name), "", &mut r);
            }
            None => {
                let mut r = Reader::new(&t);
                return self.reserve(None, name, &mut r);
            }
        };
        self.reserve(Some(name), what.trim_start_matches('.'), &mut r)
    }

    fn reserve(&mut self, name: Option<&str>, what: &str, r: &mut Reader) -> Res<()> {
        let mut members = vec![];
        let size = match what.to_ascii_lowercase().as_str() {
            "" => 0,
            "db" | "byte" | "byt" => 1,
            "dw" | "word" => 2,
            "dl" | "long" => 3,
            "dd" => 4,
            w @ ("dsb" | "ds" | "dsw" | "dsl" | "dsd") => {
                let n = u32::try_from(self.number(r)?).map_err(|_| "a negative size")?;
                n * match w {
                    "dsw" => 2,
                    "dsl" => 3,
                    "dsd" => 4,
                    _ => 1,
                }
            }
            "instanceof" => {
                let Some(Tok::Name(n)) = r.token() else { return Err("of which structure?".into()) };
                let of = self.structs.get(n).cloned().ok_or(format!("there is no structure {n}"))?;
                let count = if r.done() { 1 } else { self.number(r)? as u32 };
                members.extend(of.members.iter().map(|(m, at, z)| (m.clone(), *at, *z)));
                for k in 0..if count > 1 || !r.t.is_empty() && r.t.len() > 2 { count } else { 0 } {
                    members.push((format!("{}", k + 1), k * of.size, of.size));
                    members.extend(of.members.iter().map(|(m, at, z)| (format!("{}.{m}", k + 1), k * of.size + at, *z)));
                }
                of.size * count
            }
            w => return Err(format!("{w} does not make a variable")),
        };
        r.end()?;
        let name = name.map(|n| n.to_string());
        if let Some((_, s)) = &mut self.building {
            if let Some(n) = name {
                s.members.push((n.clone(), s.size, size));
                s.members.extend(members.into_iter().map(|(m, at, z)| (format!("{n}.{m}"), s.size + at, z)));
            }
            s.size += size;
            return Ok(());
        }
        let s = self.section()?;
        if let Some(n) = name {
            s.labels.push((n.clone(), s.size));
            s.labels.extend(members.into_iter().map(|(m, at, _)| (format!("{n}.{m}"), s.size + at)));
        }
        s.size += size;
        Ok(())
    }

    /// A variable of this file in a slot that starts behind the first 256 bytes.
    fn beyond_page_0(&self, name: &str) -> bool {
        let start = |s: &Section| s.slot.and_then(|k| *self.object.map.as_ref()?.slots.get(k as usize)?).map_or(0, |s| s.0);
        self.object.sections.iter().any(|s| s.kind == Kind::Ram && start(s) > 0xff && s.labels.iter().any(|l| l.0 == name))
    }

    fn instruction(&mut self, name: &str, size: Size, rest: &str) -> Res<()> {
        let s = self.section()?;
        s.instructions.push(s.size);
        let t = tokens(rest)?;
        let (mut mode, e, mut size) = {
            let (m, e, z) = self.operand(name, size, &t)?;
            // `lda name.b` of a variable that no byte reaches: PVSnesLib 4.6.0
            // has it, and its WLA-DX takes a word.
            let z = z.filter(|z| *z != 1 || !matches!(&e, Some(Expr::Name(n)) if self.beyond_page_0(n)));
            (m, e, size.or(z))
        };
        if mode == Mode::Banks {
            let mut r = Reader::new(&t);
            let mut from = r.expr()?;
            let to = if r.done() {
                // `mvn $7e7f`
                let both = std::mem::replace(&mut from, Expr::Num(0.0));
                from = Expr::Un(Un::High, Box::new(both.clone()));
                Expr::Un(Un::Low, Box::new(both))
            } else {
                r.expect(",")?;
                r.expr()?
            };
            r.end()?;
            self.emit(&[op::opcode(name, mode).unwrap()])?;
            for e in [to, from] {
                self.value(Field::Byte, e)?;
            }
            return Ok(());
        }
        let Some(e) = e else {
            let c = op::opcode(name, mode).ok_or(format!("{name} needs an operand"))?;
            return self.emit(&[c]);
        };
        let value = self.known(&e)?;
        // How wide the address is.
        let family: &[(u8, Mode)] = match mode {
            Mode::Abs => &[(1, Mode::Dp), (2, Mode::Abs), (3, Mode::Long)],
            Mode::AbsX => &[(1, Mode::DpX), (2, Mode::AbsX), (3, Mode::LongX)],
            Mode::AbsY => &[(1, Mode::DpY), (2, Mode::AbsY)],
            Mode::IndDp => &[(1, Mode::IndDp), (2, Mode::IndAbs)],
            Mode::IndDpX => &[(1, Mode::IndDpX), (2, Mode::IndAbsX)],
            Mode::LongDp => &[(1, Mode::LongDp), (2, Mode::LongAbs)],
            _ => &[],
        };
        if !family.is_empty() {
            let want = size.unwrap_or(match value {
                Some(v) if v > 0xffff => 3,
                Some(v) if !(0..=0xff).contains(&v) => self.address.max(2),
                _ => self.address,
            });
            let can = || family.iter().filter(|(_, m)| op::opcode(name, *m).is_some());
            let fits = if size.is_some() { can().find(|f| f.0 == want) } else { can().find(|f| f.0 >= want).or(can().next_back()) };
            let Some(f) = fits else { return Err(format!("{name} has no such operand")) };
            mode = f.1;
            size = Some(f.0);
        }
        let c = op::opcode(name, mode).ok_or(format!("{name} has no such operand"))?;
        let field = match mode {
            Mode::Rel8 => Field::Rel8,
            Mode::Rel16 => Field::Rel16,
            Mode::Word => Field::Word,
            Mode::ImmA | Mode::ImmX => match size.unwrap_or(if mode == Mode::ImmA { self.accu } else { self.index }) {
                1 => Field::Byte,
                2 => Field::Word,
                _ => return Err("a value of three bytes".into()),
            },
            Mode::Abs | Mode::AbsX | Mode::AbsY | Mode::IndAbs | Mode::IndAbsX | Mode::LongAbs => Field::Word,
            Mode::Long | Mode::LongX => Field::Long,
            _ => Field::Byte,
        };
        self.emit(&[c])?;
        self.value(field, e)?;
        if let (Mode::Imm8, "rep" | "sep", Some(v)) = (mode, name, value) {
            let bytes = if name == "sep" { 1 } else { 2 };
            if v & 0x20 != 0 {
                self.accu = bytes;
            }
            if v & 0x10 != 0 {
                self.index = bytes;
            }
        }
        Ok(())
    }

    /// The kind of an operand, as if its addresses had two bytes or, in
    /// brackets, one; and its value.
    fn operand(&self, name: &str, asked: Size, t: &[Tok]) -> Res<(Mode, Option<Expr>, Size)> {
        // (`inc a`, but `sta a` and `inc.w a` mean a variable of that name.)
        let of_a = asked.is_none() && op::opcode(name, Mode::None).is_some();
        if t.is_empty() || of_a && matches!(t, [Tok::Name(a)] if a.eq_ignore_ascii_case("a")) {
            return Ok((Mode::None, None, None));
        }
        if op::opcode(name, Mode::Banks).is_some() {
            return Ok((Mode::Banks, None, None));
        }
        // To an anonymous label.
        if let Some(Tok::P(c @ ("+" | "-"))) = t.first().filter(|c| t.iter().all(|x| x == *c)) {
            let n = c.repeat(t.len());
            let seen = self.anonymous.get(&n).copied().unwrap_or(0);
            let to = Expr::Name(format!("{n}#{}", if *c == "+" { seen + 1 } else { seen }));
            let mode = [Mode::Rel8, Mode::Rel16, Mode::Abs].into_iter().find(|m| op::opcode(name, *m).is_some());
            return Ok((mode.ok_or(format!("{name} does not go to a label"))?, Some(to), None));
        }
        let mut r = Reader::new(t);
        if r.take("#") {
            // (`ldy #,0` is in PVSnesLib, and WLA-DX takes it as `ldy #0`.)
            r.take(",");
            let (e, z) = r.sized_expr()?;
            r.end()?;
            let m = [Mode::ImmA, Mode::ImmX, Mode::Imm8, Mode::Word].into_iter().find(|m| op::opcode(name, *m).is_some());
            return Ok((m.ok_or(format!("{name} takes no number"))?, Some(e), z));
        }
        for m in [Mode::Rel8, Mode::Rel16, Mode::Word, Mode::Imm8] {
            if op::opcode(name, m).is_some() {
                let e = r.expr()?;
                r.end()?;
                return Ok((m, Some(e), None));
            }
        }
        if r.take("[") {
            let (e, z) = r.sized_expr()?;
            r.expect("]")?;
            let y = r.take(",");
            if y && !r.take_word("y") {
                return Err("only y can follow".into());
            }
            r.end()?;
            return Ok((if y { Mode::LongDpY } else { Mode::LongDp }, Some(e), z));
        }
        if r.take("(") {
            // `(d),y`, or an expression that starts with a bracket?
            if let Ok((e, z)) = r.sized_expr() {
                let m = if r.take(",") {
                    if r.take_word("x") && r.take(")") {
                        Some(Mode::IndDpX)
                    } else if r.take_word("s") && r.take(")") && r.take(",") && r.take_word("y") {
                        Some(Mode::StackY)
                    } else {
                        None
                    }
                } else if r.take(")") {
                    if r.take(",") {
                        r.take_word("y").then_some(Mode::IndDpY)
                    } else {
                        Some(Mode::IndDp)
                    }
                } else {
                    None
                };
                // (`lda.w (a)` has no indirect form: the brackets are part of
                // the value.)
                let wide = m == Some(Mode::IndDp) && asked == Some(2) && op::opcode(name, Mode::IndAbs).is_none();
                if let Some(m) = m.filter(|_| r.done() && !wide) {
                    return Ok((m, Some(e), z));
                }
            }
            r.at = 0;
        }
        let (e, z) = r.sized_expr()?;
        let m = if r.take(",") {
            match r.word().as_deref() {
                Some("x") => Mode::AbsX,
                Some("y") => Mode::AbsY,
                Some("s") => Mode::Stack,
                _ => return Err("x, y or s is expected".into()),
            }
        } else {
            Mode::Abs
        };
        r.end()?;
        Ok((m, Some(e), z))
    }
}

/// The line that closes the block that starts at `k`.
fn matching(lines: &[Line], k: usize) -> Option<usize> {
    let mut open: Vec<usize> = vec![];
    for (n, l) in lines.iter().enumerate().skip(k) {
        let Some(d) = directive(&l.text) else { continue };
        if let Some(b) = BLOCKS.iter().position(|b| b.0.contains(&d.as_str())) {
            open.push(b);
        } else if open.last().is_some_and(|b| BLOCKS[*b].1.contains(&d.as_str())) {
            open.pop();
            if open.is_empty() {
                return Some(n);
            }
        }
    }
    None
}

/// A name in the expression that has no value yet.
fn unknown(e: &Expr, defines: &HashMap<String, Expr>) -> Option<String> {
    match e {
        Expr::Name(n) if !defines.contains_key(n) => Some(n.clone()),
        Expr::Un(_, a) => unknown(a, defines),
        Expr::Bin(_, a, b) => unknown(a, defines).or_else(|| unknown(b, defines)),
        Expr::Call(_, a) => a.iter().find_map(|a| unknown(a, defines)),
        _ => None,
    }
}

/// A function with its arguments put in.
pub fn call(functions: &HashMap<String, (Vec<String>, Expr)>, name: &str, args: &[Expr]) -> Res<Expr> {
    let un = |op| match args {
        [a] => Ok(Expr::Un(op, Box::new(a.clone()))),
        _ => Err(format!("{name} takes one argument")),
    };
    match name.to_ascii_lowercase().as_str() {
        "lobyte" => return un(Un::Low),
        "hibyte" => return un(Un::High),
        "bankbyte" | "bank" => return un(Un::Bank),
        "loword" => return Ok(Expr::Bin(crate::expr::Bin::And, Box::new(args.first().cloned().ok_or("loword of what?")?), Box::new(Expr::Num(65535.0)))),
        _ => {}
    }
    let (names, body) = functions.get(name).ok_or(format!("there is no function {name}"))?;
    if names.len() != args.len() {
        return Err(format!("{name} takes {} arguments", names.len()));
    }
    fn put(e: &Expr, names: &[String], args: &[Expr]) -> Expr {
        let sub = |e: &Expr| Box::new(put(e, names, args));
        match e {
            Expr::Name(n) => names.iter().position(|x| x == n).map_or(e.clone(), |k| args[k].clone()),
            Expr::Un(op, a) => Expr::Un(*op, sub(a)),
            Expr::Bin(op, a, b) => Expr::Bin(*op, sub(a), sub(b)),
            Expr::Call(n, a) => Expr::Call(n.clone(), a.iter().map(|a| put(a, names, args)).collect()),
            e => e.clone(),
        }
    }
    Ok(put(body, names, args))
}

/// Arguments of a macro: divided by commas that are in no string or bracket,
/// or by the space between two values.
fn split_args(text: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut depth, mut quoted, mut one) = (0, false, String::new());
    for (k, c) in text.char_indices() {
        if c.is_whitespace() && !quoted && depth == 0 {
            let ends = one.ends_with(|c| is_name(c) || matches!(c, ')' | ']' | '"' | '\''));
            let starts = text[k..].trim_start().starts_with(|c| is_name(c) || matches!(c, '(' | '[' | '"' | '\'' | '$' | '#' | ':'));
            if ends && starts {
                out.push(std::mem::take(&mut one).trim().to_string());
                continue;
            }
        }
        match c {
            '"' => quoted = !quoted,
            '(' | '[' if !quoted => depth += 1,
            ')' | ']' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(one.trim().to_string());
                one.clear();
                continue;
            }
            _ => {}
        }
        one.push(c);
    }
    if !one.trim().is_empty() || !out.is_empty() {
        out.push(one.trim().to_string());
    }
    out
}
