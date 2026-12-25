//! Declarations, types from specifiers/declarators, and statements.

use crate::hir::{self, GlobalId, Linkage, LocalId, Section, StmtKind};
use crate::init::ConstVal;
use crate::types::*;
use loomcc_parse::ast::{self, DeclaratorKind, Storage, TypeSpec};
use loomcc_pp::{Diag, Loc};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub(crate) enum Sym {
    Local(LocalId),
    Global(GlobalId),
    EnumConst(i64, Ty),
    Typedef(Ty),
}

pub(crate) struct FuncState {
    pub locals: Vec<hir::Local>,
    pub ret: Ty,
    pub variadic: bool,
    pub name: String,
    /// Stack of open switches: collected case values and default.
    pub switches: Vec<(Vec<(i64, i64, u32)>, Option<u32>, Ty)>,
    pub next_case: u32,
    pub loops: u32,
    pub breakable: u32,
    pub labels_defined: HashSet<String>,
    pub labels_used: Vec<(String, Loc)>,
}

pub struct Checker {
    pub types: Types,
    pub globals: Vec<hir::Global>,
    pub(crate) scopes: Vec<HashMap<String, Sym>>,
    pub tags: Vec<HashMap<String, Ty>>,
    pub diags: Vec<Diag>,
    pub(crate) func: Option<FuncState>,
    pub(crate) string_count: u32,
    pub(crate) static_local_count: u32,
    pub unit_name: String,
    pub interrupt_roots: HashSet<String>,
    /// The next index is directly inside `&`.
    pub under_address_of: bool,
    pub asm: Vec<hir::Assembly>,
    /// The unit names handlers itself (`#pragma loomcc interrupt`).
    pub(crate) interrupt_pragma: bool,
    pub(crate) kr_names: Vec<String>,
    /// Tags declared in the most recent function declarator's parameter
    /// list: a definition's body scope inherits them (6.2.1p4).
    pub(crate) param_tags: HashMap<String, Ty>,
    /// Globals by name (declare_global merges by name; a linear search was
    /// quadratic in the number of file-scope declarations).
    pub(crate) global_index: HashMap<String, u32>,
    pub(crate) register_locals: HashSet<LocalId>,
    /// The values of `constexpr` numbers.
    pub(crate) constants: HashMap<hir::GlobalId, ConstVal>,
}

pub(crate) struct DeclInfo {
    pub name: Option<String>,
    pub ty: Ty,
    pub loc: Loc,
    /// For a function declarator directly on the name: parameter names and
    /// types (after adjustment), for definitions.
    pub params: Vec<(Option<String>, Ty, Loc)>,
}

impl Checker {
    pub fn new(layout: Layout, unit_name: &str) -> Checker {
        let mut c = Checker {
            types: Types::new(layout),
            globals: Vec::new(),
            scopes: vec![HashMap::new()],
            tags: vec![HashMap::new()],
            diags: Vec::new(),
            func: None,
            string_count: 0,
            static_local_count: 0,
            unit_name: unit_name.to_string(),
            interrupt_roots: HashSet::new(),
            under_address_of: false,
            asm: vec![],
            interrupt_pragma: false,
            kr_names: Vec::new(),
            param_tags: HashMap::new(),
            global_index: HashMap::new(),
            register_locals: HashSet::new(),
            constants: HashMap::new(),
        };
        // __builtin_va_list: a pointer-sized opaque type.
        let vl = c.types.ptr(Types::CHAR);
        c.scopes[0].insert("__builtin_va_list".into(), Sym::Typedef(vl));
        c
    }

    pub(crate) fn error(&mut self, loc: Loc, msg: impl Into<String>) {
        self.diags.push(Diag::error(loc, msg));
    }

    pub(crate) fn warn(&mut self, loc: Loc, msg: impl Into<String>) {
        self.diags.push(Diag::warning(loc, msg));
    }

    pub(crate) fn lookup(&self, name: &str) -> Option<Sym> {
        for s in self.scopes.iter().rev() {
            if let Some(sym) = s.get(name) {
                return Some(sym.clone());
            }
        }
        None
    }

    fn lookup_tag(&self, name: &str) -> Option<Ty> {
        for s in self.tags.iter().rev() {
            if let Some(t) = s.get(name) {
                return Some(*t);
            }
        }
        None
    }

    /// Declares `name` in the current scope: once, unless it is a typedef of
    /// the same type or an object or function with linkage (6.7p3).
    fn bind(&mut self, name: &str, sym: Sym, loc: Loc) {
        let scope = self.scopes.last().unwrap();
        let object = |s: &Sym| matches!(s, Sym::Local(_) | Sym::Global(_));
        let clash = match (scope.get(name), &sym) {
            (None, _) => None,
            (Some(Sym::Typedef(a)), Sym::Typedef(b)) if self.types.compatible(*a, *b) => None,
            (Some(Sym::Typedef(a)), Sym::Typedef(b)) => {
                Some(format!("typedef redefinition with different types ('{}' vs '{}')", self.types.display(*b), self.types.display(*a)))
            }
            // Objects with linkage: declare_global and check_linkage compared them.
            (Some(Sym::Global(a)), Sym::Global(b)) if a == b || self.at_file_scope() => None,
            (Some(old), new) if object(old) && object(new) => Some(format!("redefinition of '{name}'")),
            _ => Some(format!("redefinition of '{name}' as a different kind of symbol")),
        };
        if let Some(m) = clash {
            self.error(loc, m);
        }
        self.scopes.last_mut().unwrap().insert(name.to_string(), sym);
    }

    pub(crate) fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.tags.push(HashMap::new());
    }

    pub(crate) fn pop_scope(&mut self) {
        self.scopes.pop();
        self.tags.pop();
    }

    pub(crate) fn at_file_scope(&self) -> bool {
        self.func.is_none()
    }

    pub fn check_unit(&mut self, tu: &ast::TranslationUnit) {
        for item in &tu.items {
            match item {
                ast::ExternalDecl::Function(f) => self.function_def(f),
                ast::ExternalDecl::Decl(d) => self.declaration(d, &mut Vec::new()),
                ast::ExternalDecl::StaticAssert(s) => self.static_assert(s),
                ast::ExternalDecl::Pragma(p, loc) => self.pragma(p, *loc),
                ast::ExternalDecl::Asm(..) => {}
            }
        }
        // (It may name what comes after it.)
        for item in &tu.items {
            if let ast::ExternalDecl::Asm(text, loc) = item {
                let a = self.assembly(text, *loc);
                self.asm.push(a);
            }
        }
        let incomplete = |g: &&hir::Global| !g.is_func && g.defined && self.types.is_record(g.ty) && !self.types.is_complete(g.ty);
        let never: Vec<_> = self.globals.iter().filter(incomplete).map(|g| (g.loc, g.name.clone(), self.types.display(g.ty))).collect();
        for (loc, name, ty) in never {
            self.error(loc, format!("variable '{name}' has type '{ty}', which is never completed"));
        }
        // Tentative definitions become zero-initialised definitions.
        for g in &mut self.globals {
            if !g.is_func && g.defined && g.init.is_none() {
                if !self.types.is_complete(g.ty) {
                    if let TyKind::Array(e, None) = self.types.kind(g.ty).clone() {
                        // `int a[];` at file scope: one element (C17 6.9.2p5).
                        g.ty = self.types.array(e, Some(1));
                    }
                }
                let size = self.types.size(g.ty) as usize;
                g.init = Some(hir::StaticInit { bytes: vec![0; size], relocs: vec![] });
                g.section = if self.types.is_const(g.ty) { Section::Rodata } else { Section::Bss };
            }
        }
        let late = |g: &&hir::Global| g.section == Section::Data && g.align as u64 > self.types.align(g.ty);
        for (loc, name) in self.globals.iter().filter(late).map(|g| (g.loc, g.name.clone())).collect::<Vec<_>>() {
            self.warn(loc, format!("'{name}' is not aligned: variables with a value to begin with are copied to RAM as a whole; 'const' ones and those that begin with 0 can be"));
        }
        for name in self.interrupt_roots.clone() {
            if let Some(g) = self.globals.iter_mut().find(|g| g.name == name && g.is_func) {
                if let Some(f) = &mut g.func {
                    f.interrupt = true;
                }
            }
        }
    }

    fn pragma(&mut self, p: &str, _loc: Loc) {
        // `#pragma loomcc interrupt(name)`
        let t: Vec<&str> = p.split(|c: char| c.is_whitespace() || c == '(' || c == ')').filter(|s| !s.is_empty()).collect();
        if t.len() >= 3 && t[0] == "loomcc" && t[1] == "interrupt" {
            self.interrupt_pragma = true;
            for n in &t[2..] {
                self.interrupt_roots.insert(n.to_string());
            }
        }
    }

    pub(crate) fn static_assert(&mut self, s: &ast::StaticAssert) {
        let e = self.expr(&s.cond);
        match self.eval_int(&e) {
            Some(0) => {
                let m = s.message.clone().unwrap_or_default();
                self.error(s.loc, format!("static assertion failed {}", m));
            }
            Some(_) => {}
            None => self.error(s.loc, "static assertion expression is not an integer constant expression"),
        }
    }

    // ------------------------------------------------------------------ types

    /// The type named by declaration specifiers (without declarator).
    pub(crate) fn specs_type(&mut self, specs: &ast::DeclSpecs) -> Ty {
        let base = match &specs.ty {
            TypeSpec::Keywords(k) => self.keyword_type(k, specs.loc),
            TypeSpec::Struct(s) => self.struct_type(s),
            TypeSpec::Enum(e) => self.enum_type(e),
            TypeSpec::TypedefName(n) => match self.lookup(n) {
                Some(Sym::Typedef(t)) => t,
                _ => {
                    self.error(specs.loc, format!("unknown type name '{}'", n));
                    Types::INT
                }
            },
            TypeSpec::TypeofExpr(e) => {
                let e = self.expr(e);
                e.ty
            }
            TypeSpec::TypeofType(t) => self.type_name(t),
            TypeSpec::AutoOf(e) => {
                let e = self.unevaluated(e);
                self.types.unqual(e.ty)
            }
        };
        let mut q = 0;
        if specs.quals.is_const {
            q |= Q_CONST;
        }
        if specs.quals.is_volatile {
            q |= Q_VOLATILE;
        }
        if specs.quals.is_restrict {
            // 6.7.3p2: restrict qualifies only pointers to object types.
            if !self.types.is_ptr(base) {
                self.error(specs.loc, format!("restrict requires a pointer type ('{}' is invalid)", self.types.display(base)));
            } else {
                q |= Q_RESTRICT;
            }
        }
        self.types.with_quals(base, q)
    }

    fn keyword_type(&mut self, k: &ast::BaseKeywords, loc: Loc) -> Ty {
        let unsigned = k.unsigned > 0;
        let bases = [k.void, k.char, k.float, k.double, k.bool_, k.int128].iter().filter(|&&c| c > 0).count()
            + (k.int > 0 && (k.void + k.char + k.float + k.bool_ + k.int128 + k.double) > 0) as usize;
        let bad = bases > 1
            || k.void > 1
            || k.char > 1
            || k.int > 1
            || k.short > 1
            || k.long > 2
            || (k.short > 0 && k.long > 0)
            || ((k.short > 0 || k.long > 0) && (k.char + k.void + k.float + k.bool_) > 0)
            || (k.long > 1 && k.double > 0)
            || ((k.signed > 0 || k.unsigned > 0) && (k.void + k.float + k.double + k.bool_) > 0);
        if bad {
            self.error(loc, "cannot combine these type specifiers");
        }
        if *k == ast::BaseKeywords::default() {
            self.warn(loc, "type specifier missing, defaults to 'int'");
        }
        if k.signed > 0 && unsigned {
            self.error(loc, "both 'signed' and 'unsigned' in declaration specifiers");
        }
        if k.void > 0 {
            return Types::VOID;
        }
        if k.bool_ > 0 {
            return Types::BOOL;
        }
        if k.float > 0 {
            return Types::FLOAT;
        }
        if k.double > 0 {
            return if k.long > 0 { Types::LDOUBLE } else { Types::DOUBLE };
        }
        if k.char > 0 {
            return if unsigned {
                Types::UCHAR
            } else if k.signed > 0 {
                Types::SCHAR
            } else {
                Types::CHAR
            };
        }
        if k.int128 > 0 {
            self.error(loc, "__int128 is not supported");
            return Types::LLONG;
        }
        if k.short > 0 {
            return if unsigned { Types::USHORT } else { Types::SHORT };
        }
        match k.long {
            0 => {
                if unsigned {
                    Types::UINT
                } else {
                    Types::INT
                }
            }
            1 => {
                if unsigned {
                    Types::ULONG
                } else {
                    Types::LONG
                }
            }
            _ => {
                if unsigned {
                    Types::ULLONG
                } else {
                    Types::LLONG
                }
            }
        }
    }

    fn struct_type(&mut self, s: &ast::StructSpec) -> Ty {
        let is_union = s.kind == ast::StructKind::Union;
        // Reference to an existing tag (`struct S` without a body) resolves
        // through enclosing scopes; a definition or `struct S;` declares in
        // the current scope.
        let existing_here = s.name.as_ref().and_then(|n| self.tags.last().unwrap().get(n).copied());
        let ty = match (&s.name, &s.members) {
            (Some(n), None) => match self.lookup_tag(n) {
                Some(t) => t,
                None => self.new_record(Some(n.clone()), is_union),
            },
            (Some(n), Some(_)) => match existing_here {
                Some(t) if !self.types.is_complete(t) => t,
                Some(_) => {
                    self.error(s.loc, format!("redefinition of '{}'", n));
                    self.new_record(Some(n.clone()), is_union)
                }
                None => self.new_record(Some(n.clone()), is_union),
            },
            (None, _) => self.new_record(None, is_union),
        };
        if let TyKind::Record(r) = self.types.kind(ty).clone() {
            if self.types.records[r.0 as usize].is_union != is_union {
                self.error(s.loc, "use of tag with the wrong kind (struct/union)");
            }
        }
        if let Some(members) = &s.members {
            if members.iter().all(|m| !matches!(m, ast::MemberDecl::Field { .. })) {
                // 6.7.2.1p8: the member list needs a member (empty structs are a GNU extension).
                self.warn(s.loc, format!("empty {} is a GNU extension", if is_union { "union" } else { "struct" }));
            }
            let mut fields = Vec::new();
            for m in members {
                match m {
                    ast::MemberDecl::StaticAssert(sa) => self.static_assert(sa),
                    ast::MemberDecl::Field { specs, declarators, loc } => {
                        let base = self.specs_type(specs);
                        if declarators.is_empty() {
                            // Anonymous struct/union member.
                            if self.types.is_record(base) {
                                fields.push((None, base, None));
                            } else {
                                self.warn(*loc, "declaration does not declare anything");
                            }
                            continue;
                        }
                        for (d, width) in declarators {
                            let (name, fty, floc) = match d {
                                Some(d) => {
                                    let info = self.declarator(d, base);
                                    (info.name, info.ty, info.loc)
                                }
                                None => (None, base, *loc),
                            };
                            let w = match width {
                                Some(we) => {
                                    let e = self.expr(we);
                                    match self.eval_int(&e) {
                                        Some(v) if v >= 0 && (v as u64) <= self.types.size(fty) * 8 => {
                                            if !self.types.is_integer(fty) {
                                                self.error(floc, "bit-field has non-integer type");
                                            }
                                            Some(v as u32)
                                        }
                                        _ => {
                                            self.error(floc, "invalid bit-field width");
                                            Some(1)
                                        }
                                    }
                                }
                                None => None,
                            };
                            if w.is_none() && !self.types.is_complete(fty) {
                                // Flexible array member.
                                if let TyKind::Array(e, None) = self.types.kind(fty).clone() {
                                    if is_union || !fields.iter().any(|f| f.0.is_some()) {
                                        self.warn(floc, "a flexible array member that is not after other members of a struct is a GNU extension");
                                    }
                                    let z = self.types.array(e, Some(0));
                                    fields.push((name, z, None));
                                    continue;
                                }
                                self.error(floc, format!("field has incomplete type '{}'", self.types.display(fty)));
                                continue;
                            }
                            if w == Some(0) && name.is_some() {
                                self.error(floc, "named bit-field has zero width");
                            }
                            fields.push((name, fty, w));
                        }
                    }
                }
            }
            for i in 0..fields.len() {
                if let Some(n) = &fields[i].0 {
                    if fields[..i].iter().any(|f| f.0.as_ref() == Some(n)) {
                        self.error(s.loc, format!("duplicate member '{}'", n));
                    }
                }
                // The members of an anonymous struct are the outer one's too.
                let inner = |f: &(Option<String>, Ty, Option<u32>)| if f.0.is_none() { self.types.member_names(f.1) } else { vec![] };
                let twice =
                    inner(&fields[i]).into_iter().find(|n| fields.iter().enumerate().any(|(k, f)| f.0.as_ref() == Some(n) || k < i && inner(f).contains(n)));
                if let Some(n) = twice {
                    self.error(s.loc, format!("duplicate member '{n}'"));
                }
                if matches!(self.types.kind(fields[i].1), TyKind::Array(_, Some(0))) && fields[i].2.is_none() && i + 1 < fields.len() {
                    self.error(s.loc, "flexible array member must be the last member");
                }
            }
            if let TyKind::Record(r) = self.types.kind(ty).clone() {
                let packed = s.attrs.iter().any(|a| a.name == "packed");
                let pack = if packed && self.types.layout.packed { 1 } else { s.pack.unwrap_or(u64::MAX) };
                if packed && pack != 1 {
                    self.types.layout_record(r, &fields, 1);
                    let least = self.types.size(ty);
                    self.types.layout_record(r, &fields, pack);
                    let size = self.types.size(ty);
                    if size != least {
                        self.warn(s.loc, format!("'packed' has no effect, as with 816-tcc: {size} bytes, not {least}; '#pragma pack(1)' has one"));
                    }
                } else {
                    self.types.layout_record(r, &fields, pack);
                }
            }
        }
        ty
    }

    fn new_record(&mut self, name: Option<String>, is_union: bool) -> Ty {
        let id = RecordId(self.types.records.len() as u32);
        self.types.records.push(Record { is_union, name: name.clone(), complete: false, fields: vec![], size: 0, align: 1 });
        let ty = self.types.intern(TyKind::Record(id), 0);
        if let Some(n) = name {
            self.tags.last_mut().unwrap().insert(n, ty);
        }
        ty
    }

    fn enum_type(&mut self, e: &ast::EnumSpec) -> Ty {
        let ty = match (&e.name, &e.variants) {
            (Some(n), None) => match self.lookup_tag(n) {
                Some(t) => t,
                None => {
                    self.warn(e.loc, format!("'enum {n}' is used before its enumerators are declared"));
                    self.new_enum(Some(n.clone()))
                }
            },
            (Some(n), Some(_)) => match self.tags.last().unwrap().get(n).copied() {
                Some(t) => t,
                None => self.new_enum(Some(n.clone())),
            },
            (None, _) => self.new_enum(None),
        };
        // `enum name : u8`: the type itself, with names for its values.
        let mut constant = Types::INT;
        let mut ty = ty;
        if let Some(f) = &e.fixed {
            constant = self.specs_type(f);
            constant = self.types.unqual(constant);
            if self.types.is_integer(constant) {
                ty = constant;
                if let Some(n) = &e.name {
                    self.tags.last_mut().unwrap().insert(n.clone(), ty);
                }
            } else {
                self.error(e.loc, format!("an enum cannot be of type '{}'", self.types.display(constant)));
                constant = Types::INT;
            }
        } else if self.types.is_integer(ty) && !matches!(self.types.kind(ty), TyKind::Enum(_)) {
            constant = ty;
        }
        if let Some(vs) = &e.variants {
            if vs.is_empty() {
                self.error(e.loc, "an enum needs an enumerator");
            }
            // `None`: the previous enumerator was the largest representable
            // value, so an implicit successor overflows (6.7.2.2p3).
            let mut cur: Option<i64> = Some(0);
            for v in vs {
                if let Some(ve) = &v.value {
                    let x = self.expr(ve);
                    match self.eval_int(&x) {
                        Some(val) => cur = Some(val),
                        None => {
                            self.error(v.loc, "enumerator value is not an integer constant");
                            cur = Some(0);
                        }
                    }
                }
                let Some(next) = cur else {
                    self.error(v.loc, format!("enumerator value for '{}' overflows", v.name));
                    self.scopes.last_mut().unwrap().insert(v.name.clone(), Sym::EnumConst(0, constant));
                    cur = Some(1);
                    continue;
                };
                if e.fixed.is_some() || constant != Types::INT {
                    if self.wrap_to(next, constant) != next {
                        self.error(v.loc, format!("enumerator value {next} does not fit in '{}'", self.types.display(constant)));
                    }
                } else if next < i16::MIN as i64 || next > i16::MAX as i64 {
                    // C17 requires enumerators to fit in int (16 bits here).
                    self.warn(v.loc, format!("enumerator value {} does not fit in a 16-bit int", next));
                }
                if self.scopes.last().unwrap().contains_key(&v.name) {
                    self.error(v.loc, format!("redefinition of '{}'", v.name));
                }
                self.scopes.last_mut().unwrap().insert(v.name.clone(), Sym::EnumConst(next, constant));
                cur = next.checked_add(1);
            }
            if let TyKind::Enum(id) = self.types.kind(ty).clone() {
                self.types.enums[id.0 as usize].complete = true;
            }
        }
        ty
    }

    fn new_enum(&mut self, name: Option<String>) -> Ty {
        let id = EnumId(self.types.enums.len() as u32);
        self.types.enums.push(EnumInfo { name: name.clone(), complete: false });
        let ty = self.types.intern(TyKind::Enum(id), 0);
        if let Some(n) = name {
            self.tags.last_mut().unwrap().insert(n, ty);
        }
        ty
    }

    pub(crate) fn type_name(&mut self, t: &ast::TypeName) -> Ty {
        let base = self.specs_type(&t.specs);
        self.declarator(&t.declarator, base).ty
    }

    /// Applies a declarator to a base type.
    pub(crate) fn declarator(&mut self, d: &ast::Declarator, base: Ty) -> DeclInfo {
        match &d.kind {
            DeclaratorKind::Ident(n) => DeclInfo { name: n.clone(), ty: base, loc: d.loc, params: vec![] },
            DeclaratorKind::Pointer(q, inner) => {
                let p = self.types.ptr(base);
                let mut quals = 0;
                if q.is_const {
                    quals |= Q_CONST;
                }
                if q.is_volatile {
                    quals |= Q_VOLATILE;
                }
                if q.is_restrict {
                    quals |= Q_RESTRICT;
                }
                let p = self.types.with_quals(p, quals);
                self.declarator(inner, p)
            }
            DeclaratorKind::Array { inner, size, .. } => {
                if self.types.is_func(base) {
                    self.error(d.loc, "array of functions");
                }
                if self.types.is_void(base) {
                    self.error(d.loc, "array has incomplete element type 'void'");
                }
                // (An enum without its enumerators is an int all the same.)
                let known = |c: &Checker, t: Ty| c.types.is_complete(t) || !(c.types.is_record(t) || c.types.is_array(t));
                if !known(self, base) {
                    self.error(d.loc, format!("array has incomplete element type '{}'", self.types.display(base)));
                    let a = self.types.array(Types::INT, Some(1));
                    return self.declarator(inner, a);
                }
                let n = match size {
                    None => None,
                    Some(e) => {
                        let x = self.expr(e);
                        match self.eval_int(&x) {
                            Some(0) => {
                                self.warn(d.loc, "zero size arrays are an extension");
                                Some(0)
                            }
                            Some(v) if v >= 0 => Some(v as u64),
                            Some(_) => {
                                self.error(d.loc, "array has negative size");
                                Some(1)
                            }
                            None => {
                                self.error(d.loc, "variable-length arrays are not supported");
                                Some(1)
                            }
                        }
                    }
                };
                // The 65816 addresses 16 MiB: no object can be larger.
                let n = match n {
                    Some(k) if self.types.size(base).saturating_mul(k) > 0x100_0000 => {
                        self.error(d.loc, "array is too large (larger than the 16 MiB address space)");
                        Some(1)
                    }
                    other => other,
                };
                let a = self.types.array(base, n);
                self.declarator(inner, a)
            }
            DeclaratorKind::Function { inner, params, variadic, unprototyped, old_names } => {
                if self.types.is_func(base) || self.types.is_array(base) {
                    self.error(d.loc, "function cannot return a function or an array");
                }
                let mut ptys = Vec::new();
                let mut pinfo = Vec::new();
                // Parameters get their own scope (prototype scope); tags
                // declared there are local to it.
                self.push_scope();
                for p in params {
                    let pb = self.specs_type(&p.specs);
                    let info = self.declarator(&p.declarator, pb);
                    let t = self.adjust_param(info.ty);
                    if self.types.is_void(t) && (params.len() > 1 || *variadic) {
                        self.error(info.loc, "'void' must be the only parameter");
                    }
                    if self.types.is_void(t) && info.name.is_none() {
                        continue; // `f(V)` with `typedef void V`
                    }
                    if info.name.is_some() && pinfo.iter().any(|(n, _, _)| *n == info.name) {
                        self.error(info.loc, format!("redefinition of parameter '{}'", info.name.as_deref().unwrap_or("")));
                    }
                    ptys.push(t);
                    pinfo.push((info.name, t, info.loc));
                }
                let tags = self.tags.last().cloned().unwrap_or_default();
                self.pop_scope();
                if matches!(inner.kind, DeclaratorKind::Ident(_)) {
                    self.param_tags = tags;
                }
                for n in old_names {
                    // K&R: types come from the declaration list (default int).
                    pinfo.push((Some(n.clone()), Types::INT, d.loc));
                }
                self.kr_names = old_names.clone();
                let ret = self.types.unqual(base);
                let sig = FuncSig { ret, params: ptys, variadic: *variadic, proto: !*unprototyped && old_names.is_empty() };
                let f = self.types.func(sig);
                let mut info = self.declarator(inner, f);
                if matches!(inner.kind, DeclaratorKind::Ident(_)) {
                    info.params = pinfo;
                }
                info
            }
        }
    }

    /// Parameter type adjustment: arrays to pointers, functions to pointers.
    pub(crate) fn adjust_param(&mut self, t: Ty) -> Ty {
        match self.types.kind(t).clone() {
            TyKind::Array(e, _) => {
                let q = self.types.quals(t);
                let p = self.types.ptr(e);
                self.types.with_quals(p, q)
            }
            TyKind::Func(_) => self.types.ptr(t),
            _ => t,
        }
    }

    // ------------------------------------------------------------------ declarations

    /// Declares or finds the global for a file-scope (or extern block-scope)
    /// name.
    pub(crate) fn declare_global(&mut self, name: &str, ty: Ty, linkage: Linkage, is_func: bool, loc: Loc) -> GlobalId {
        // Same name with linkage: merge (search existing globals).
        let existing = self.global_index.get(name).map(|&i| i as usize).filter(|&i| self.globals[i].linkage_matches(linkage));
        if let Some(i) = existing {
            let g = &self.globals[i];
            let old = g.ty;
            let sizes = |t: Ty| match self.types.kind(t) {
                TyKind::Array(e, Some(n)) => Some((*e, *n)),
                _ => None,
            };
            if let (Some((e, n)), Some((f, m))) = (sizes(old), sizes(ty)) {
                // `extern u16 pad_keys[2];`, from an older PVSnesLib's header:
                // 816-tcc says nothing to it. The larger one is safe.
                if n != m && self.types.compatible(e, f) {
                    let (a, b) = (self.types.display(old), self.types.display(ty));
                    self.warn(loc, format!("'{name}' was declared with another size: '{b}' and '{a}'; it gets the larger one"));
                    self.globals[i].ty = if n > m { old } else { ty };
                    return GlobalId(i as u32);
                }
            }
            if !self.types.compatible(old, ty) && !self.composite_ok(old, ty) {
                let (a, b) = (self.types.display(old), self.types.display(ty));
                self.error(loc, format!("conflicting types for '{}' ('{}' vs '{}')", name, b, a));
            } else {
                // Complete an incomplete array type; prefer a prototype.
                let newer = self.composite(old, ty);
                self.globals[i].ty = newer;
            }
            return GlobalId(i as u32);
        }
        self.globals.push(hir::Global {
            name: name.to_string(),
            ty,
            linkage,
            is_func,
            defined: false,
            init: None,
            section: Section::Bss,
            loc,
            align: 1,
            address_taken: false,
            func: None,
        });
        self.global_index.entry(name.to_string()).or_insert((self.globals.len() - 1) as u32);
        GlobalId((self.globals.len() - 1) as u32)
    }

    /// 6.2.2p7: an identifier declared at file scope with both internal and
    /// external linkage.
    fn check_linkage(&mut self, name: &str, linkage: Linkage, loc: Loc) {
        if let Some(Sym::Global(g)) = self.scopes[0].get(name) {
            let old = self.globals[g.0 as usize].linkage;
            if old != linkage {
                let msg = if linkage == Linkage::Internal {
                    format!("static declaration of '{}' follows non-static declaration", name)
                } else {
                    format!("non-static declaration of '{}' follows static declaration", name)
                };
                self.error(loc, msg);
            }
        }
    }

    fn composite_ok(&self, a: Ty, b: Ty) -> bool {
        // Arrays of the same element type, one of unknown size; functions
        // where one side is unprototyped.
        match (self.types.kind(a), self.types.kind(b)) {
            (TyKind::Array(x, n), TyKind::Array(y, m)) => (n.is_none() || m.is_none() || n == m) && self.types.compatible(*x, *y),
            _ => false,
        }
    }

    /// The composite type (6.2.7p3), recursing through pointers and array
    /// elements (`IA *a[]` with `IA5 *a[]` completes the pointed-to array).
    fn composite(&mut self, old: Ty, new: Ty) -> Ty {
        let q = self.types.quals(old);
        match (self.types.kind(old).clone(), self.types.kind(new).clone()) {
            (TyKind::Array(e1, n1), TyKind::Array(e2, n2)) => {
                let e = self.composite(e1, e2);
                let t = self.types.array(e, n1.or(n2));
                self.types.with_quals(t, q)
            }
            (TyKind::Ptr(a), TyKind::Ptr(b)) => {
                let e = self.composite(a, b);
                let t = self.types.ptr(e);
                self.types.with_quals(t, q)
            }
            (TyKind::Func(f), TyKind::Func(g)) => {
                if !f.proto && g.proto {
                    new
                } else {
                    old
                }
            }
            _ => old,
        }
    }

    /// `_Alignas` and `aligned`, in bytes (0: none).
    fn wanted_alignment(&mut self, d: &ast::Declaration, base: Ty) -> u32 {
        let mut most = self.attributes(&d.specs.attrs, d.specs.loc);
        for a in &d.specs.align {
            let bytes = match a {
                ast::AlignSpec::Type(t) => {
                    let t = self.type_name(t);
                    Some(self.types.align(t) as i64)
                }
                ast::AlignSpec::Expr(e) => {
                    let e = self.expr(e);
                    self.eval_int(&e)
                }
            };
            match bytes.filter(|b| *b == 0 || *b <= 32768 && *b > 0 && (*b as u64).is_power_of_two()) {
                Some(b) if b as u64 > self.types.align(base) => most = most.max(b as u32),
                Some(_) => {}
                None => self.error(d.specs.loc, "an alignment is a power of 2, up to 32768"),
            }
        }
        most
    }

    /// The alignment that a variable's attributes ask for; warns of those that
    /// change what it means and that loomcc does not have.
    fn attributes(&mut self, attrs: &[ast::Attribute], loc: Loc) -> u32 {
        let mut most = 0;
        for a in attrs {
            match &*a.name {
                "aligned" => match a.args.first().and_then(|n| n.parse::<u32>().ok()).filter(|n| n.is_power_of_two() && *n <= 32768) {
                    Some(n) if a.args.len() == 1 => most = most.max(n),
                    _ => self.warn(loc, "loomcc knows 'aligned' only with a number, a power of 2 up to 32768; ignored"),
                },
                "alias" | "weak" | "section" | "constructor" | "destructor" | "cleanup" | "vector_size" | "mode" => {
                    self.warn(loc, format!("the attribute '{}' is not supported; ignored", a.name))
                }
                _ => {}
            }
        }
        most
    }

    fn align(&mut self, g: GlobalId, bytes: u32) {
        let g = &mut self.globals[g.0 as usize];
        g.align = g.align.max(bytes);
    }

    pub(crate) fn declaration(&mut self, d: &ast::Declaration, out: &mut Vec<hir::Stmt>) {
        let base = self.specs_type(&d.specs);
        let storage = d.specs.storage;
        if d.declarators.is_empty() {
            // struct/enum declaration only
            if !matches!(d.specs.ty, TypeSpec::Struct(_) | TypeSpec::Enum(_)) {
                self.warn(d.specs.loc, "declaration does not declare anything");
            }
            return;
        }
        let wanted = self.wanted_alignment(d, base);
        for id in &d.declarators {
            let info = self.declarator(&id.declarator, base);
            let Some(name) = info.name.clone() else {
                self.error(info.loc, "declaration without a name");
                continue;
            };
            if storage == Some(Storage::Typedef) {
                if id.init.is_some() {
                    self.error(info.loc, "typedef is initialized");
                }
                self.bind(&name, Sym::Typedef(info.ty), info.loc);
                continue;
            }
            let is_func = self.types.is_func(info.ty);
            self.only_in_parameters(&id.declarator);
            let aligned = wanted.max(self.attributes(&id.attrs, info.loc));
            let stays = self.at_file_scope() || storage == Some(Storage::Static) || storage == Some(Storage::Extern);
            if aligned as u64 > self.types.align(info.ty) && (is_func || !stays) {
                self.warn(info.loc, format!("'{name}' cannot be aligned to {aligned} bytes: only variables outside functions and 'static' ones can"));
            }
            if !is_func && (d.specs.inline || d.specs.noreturn) {
                let what = if d.specs.inline { "inline" } else { "_Noreturn" };
                self.warn(info.loc, format!("variable '{name}' declared '{what}', which is for functions"));
            }
            if is_func && storage == Some(Storage::Static) && !self.at_file_scope() {
                self.error(info.loc, "a function declared in a block cannot be 'static'");
                continue;
            }
            if self.at_file_scope() && matches!(storage, Some(Storage::Auto) | Some(Storage::Register)) {
                // 6.9p2.
                self.error(info.loc, format!("illegal storage class on file-scoped variable '{}'", name));
            }
            if self.at_file_scope() || storage == Some(Storage::Extern) || (is_func && storage != Some(Storage::Static)) {
                // File scope, or block-scope extern / function declaration.
                let linkage = if storage == Some(Storage::Static) {
                    Linkage::Internal
                } else if !self.at_file_scope() {
                    // Block-scope extern: the prior visible declaration's
                    // linkage, else external.
                    match self.lookup(&name) {
                        Some(Sym::Global(g)) => self.globals[g.0 as usize].linkage,
                        _ => Linkage::External,
                    }
                } else if storage == Some(Storage::Extern) {
                    match self.scopes[0].get(&name) {
                        Some(Sym::Global(g)) => self.globals[g.0 as usize].linkage,
                        _ => Linkage::External,
                    }
                } else {
                    // A prior `static` declaration keeps internal linkage
                    // (C17 6.2.2p5 for functions).
                    match self.scopes[0].get(&name) {
                        Some(Sym::Global(g)) if is_func => self.globals[g.0 as usize].linkage,
                        _ => Linkage::External,
                    }
                };
                if self.at_file_scope() {
                    self.check_linkage(&name, linkage, info.loc);
                }
                let gid = self.declare_global(&name, info.ty, linkage, is_func, info.loc);
                self.align(gid, aligned);
                self.bind(&name, Sym::Global(gid), info.loc);
                if is_func {
                    if id.init.is_some() {
                        self.error(info.loc, format!("function '{}' is initialized like a variable", name));
                    }
                    continue;
                }
                let is_definition = self.at_file_scope() && (storage != Some(Storage::Extern) || id.init.is_some());
                if is_definition && self.types.is_void(info.ty) {
                    self.error(info.loc, format!("variable '{}' has incomplete type 'void'", name));
                }
                if is_definition {
                    self.globals[gid.0 as usize].defined = true;
                }
                if let Some(init) = &id.init {
                    if !self.at_file_scope() {
                        self.error(info.loc, "'extern' variable has an initializer");
                        continue;
                    }
                    if self.globals[gid.0 as usize].init.is_some() {
                        self.error(info.loc, format!("redefinition of '{}'", name));
                    }
                    self.static_initializer(gid, init);
                    if d.specs.constexpr {
                        self.constant(gid, info.ty, init, info.loc);
                    }
                }
                continue;
            }
            // Block scope object.
            if storage == Some(Storage::Static) {
                // A static local is a global with a unique name.
                self.static_local_count += 1;
                let fname = self.func.as_ref().map(|f| f.name.clone()).unwrap_or_default();
                let gname = format!("{}.{}.{}", fname, name, self.static_local_count);
                let gid = self.declare_global(&gname, info.ty, Linkage::Internal, false, info.loc);
                self.align(gid, aligned);
                self.globals[gid.0 as usize].defined = true;
                self.bind(&name, Sym::Global(gid), info.loc);
                if let Some(init) = &id.init {
                    self.static_initializer(gid, init);
                    if d.specs.constexpr {
                        self.constant(gid, info.ty, init, info.loc);
                    }
                }
                continue;
            }
            let mut ty = info.ty;
            if self.types.is_void(ty) {
                self.error(info.loc, format!("variable '{}' has incomplete type 'void'", name));
                ty = Types::INT;
            }
            // Complete `int a[] = {...}` from the initializer.
            if let (TyKind::Array(e, None), Some(init)) = (self.types.kind(ty).clone(), &id.init) {
                let n = self.array_len_from_init(e, init);
                ty = self.types.array(e, Some(n));
            }
            if !self.types.is_complete(ty) {
                self.error(info.loc, format!("variable '{}' has incomplete type '{}'", name, self.types.display(ty)));
                ty = Types::INT;
            }
            let lid = self.new_local(&name, ty, false, info.loc);
            if storage == Some(Storage::Register) {
                self.register_locals.insert(lid);
            }
            let mut init_stmts = Vec::new();
            if let Some(init) = &id.init {
                init_stmts = self.local_initializer(lid, ty, init, info.loc);
            }
            out.push(hir::Stmt { kind: StmtKind::Decl(lid, init_stmts), loc: info.loc });
        }
    }

    /// The value of a `constexpr` number: it stands for the variable from now on.
    fn constant(&mut self, g: hir::GlobalId, ty: Ty, init: &ast::Initializer, loc: Loc) {
        let ast::Initializer::Expr(e) = init else { return };
        if !self.types.is_integer(ty) && !self.types.is_float(ty) {
            return;
        }
        let e = self.unevaluated(e);
        let e = self.convert(e, ty);
        match self.eval_const(&e) {
            Some(v @ (ConstVal::Int(_) | ConstVal::Float(_))) => {
                self.constants.insert(g, v);
            }
            _ => self.error(loc, "the value of a 'constexpr' variable has to be a constant"),
        }
    }

    /// An expression that has been, or will be, looked at in its place: here
    /// without its warnings.
    fn unevaluated(&mut self, e: &ast::Expr) -> hir::Expr {
        let n = self.diags.len();
        let e = self.expr(e);
        let e = self.rvalue(e);
        self.diags.truncate(n);
        e
    }

    /// 6.7.6.2p1: `[static 3]` and `[const 3]` are for parameters.
    fn only_in_parameters(&mut self, d: &ast::Declarator) {
        match &d.kind {
            DeclaratorKind::Ident(_) => {}
            DeclaratorKind::Pointer(_, inner) | DeclaratorKind::Function { inner, .. } => self.only_in_parameters(inner),
            DeclaratorKind::Array { inner, quals, is_static, .. } => {
                if *is_static || quals.is_const || quals.is_volatile || quals.is_restrict {
                    self.error(d.loc, "'static' or a qualifier in an array declarator outside a parameter");
                }
                self.only_in_parameters(inner);
            }
        }
    }

    pub(crate) fn new_local(&mut self, name: &str, ty: Ty, is_param: bool, loc: Loc) -> LocalId {
        let f = self.func.as_mut().expect("local outside a function");
        f.locals.push(hir::Local { name: name.to_string(), ty, is_param, address_taken: false, static_global: None, loc });
        let id = LocalId((f.locals.len() - 1) as u32);
        if is_param && !name.is_empty() {
            // `declarator` has looked for two of the same name.
            self.scopes.last_mut().unwrap().insert(name.to_string(), Sym::Local(id));
        } else if !name.is_empty() {
            self.bind(name, Sym::Local(id), loc);
        }
        id
    }

    fn function_def(&mut self, f: &ast::FunctionDef) {
        let base = self.specs_type(&f.specs);
        let mut info = self.declarator(&f.declarator, base);
        let Some(name) = info.name.clone() else {
            self.error(f.loc, "function definition without a name");
            return;
        };
        // K&R parameter types.
        if !f.old_params.is_empty() {
            let mut types_by_name: HashMap<String, Ty> = HashMap::new();
            for d in &f.old_params {
                let b = self.specs_type(&d.specs);
                for id in &d.declarators {
                    let pi = self.declarator(&id.declarator, b);
                    if let Some(n) = pi.name {
                        let t = self.adjust_param(pi.ty);
                        types_by_name.insert(n, t);
                    }
                }
            }
            for p in &mut info.params {
                if let Some(n) = &p.0 {
                    if let Some(t) = types_by_name.get(n) {
                        p.1 = *t;
                    }
                }
            }
        }
        for n in std::mem::take(&mut self.kr_names) {
            if !f.old_params.iter().any(|d| d.declarators.iter().any(|id| id.declarator.name() == Some(n.as_str()))) {
                self.warn(f.loc, format!("type of '{}' defaults to 'int'", n));
            }
        }
        if !f.old_params.is_empty() {
            if let TyKind::Func(mut sig) = self.types.kind(info.ty).clone() {
                sig.params = info.params.iter().map(|p| p.1).collect();
                sig.proto = false;
                info.ty = self.types.func(sig);
            }
        }
        let Some(sig) = self.types.sig(info.ty).cloned() else {
            self.error(f.loc, "function definition declarator is not a function");
            return;
        };
        let linkage = if f.specs.storage == Some(Storage::Static) {
            Linkage::Internal
        } else {
            match self.scopes[0].get(&name) {
                Some(Sym::Global(g)) => self.globals[g.0 as usize].linkage,
                _ => Linkage::External,
            }
        };
        self.check_linkage(&name, linkage, info.loc);
        let gid = self.declare_global(&name, info.ty, linkage, true, info.loc);
        self.bind(&name, Sym::Global(gid), info.loc);
        if self.globals[gid.0 as usize].defined {
            self.error(info.loc, format!("redefinition of '{}'", name));
        }
        if self.types.is_record(sig.ret) && !self.types.is_complete(sig.ret) {
            self.error(info.loc, format!("'{}' returns the incomplete type '{}'", name, self.types.display(sig.ret)));
        }
        self.globals[gid.0 as usize].defined = true;
        self.func = Some(FuncState {
            variadic: sig.variadic,
            locals: Vec::new(),
            ret: sig.ret,
            name: name.clone(),
            switches: Vec::new(),
            next_case: 0,
            loops: 0,
            breakable: 0,
            labels_defined: HashSet::new(),
            labels_used: Vec::new(),
        });
        self.push_scope();
        let tags = std::mem::take(&mut self.param_tags);
        self.tags.last_mut().unwrap().extend(tags);
        let mut params = Vec::new();
        for (pname, pty, ploc) in &info.params {
            if self.types.is_void(*pty) {
                self.error(*ploc, "parameter has type void");
            }
            if self.types.is_record(*pty) && !self.types.is_complete(*pty) {
                self.error(*ploc, format!("parameter has incomplete type '{}'", self.types.display(*pty)));
            }
            let lid = self.new_local(pname.as_deref().unwrap_or(""), *pty, true, *ploc);
            params.push(lid);
        }
        // __func__
        let body = self.block(&f.body, false);
        self.pop_scope();
        let st = self.func.take().unwrap();
        for (l, loc) in &st.labels_used {
            if !st.labels_defined.contains(l) {
                self.error(*loc, format!("use of undeclared label '{}'", l));
            }
        }
        let func = hir::Function { params, locals: st.locals, body, variadic: sig.variadic, interrupt: false };
        self.globals[gid.0 as usize].func = Some(func);
    }

    // ------------------------------------------------------------------ statements

    pub(crate) fn block(&mut self, b: &ast::Block, new_scope: bool) -> hir::Stmt {
        if new_scope {
            self.push_scope();
        }
        let mut out = Vec::new();
        for item in &b.items {
            match item {
                ast::BlockItem::Decl(d) => self.declaration(d, &mut out),
                ast::BlockItem::StaticAssert(s) => self.static_assert(s),
                ast::BlockItem::Stmt(s) => {
                    let st = self.stmt(s);
                    out.push(st);
                }
            }
        }
        if new_scope {
            self.pop_scope();
        }
        hir::Stmt { kind: StmtKind::Block(out), loc: b.loc }
    }

    fn cond(&mut self, e: &ast::Expr) -> hir::Expr {
        let x = self.expr(e);
        let x = self.rvalue(x);
        if !self.types.is_scalar(x.ty) {
            self.error(e.loc, format!("used type '{}' where a scalar is required", self.types.display(x.ty)));
        }
        x
    }

    pub(crate) fn stmt(&mut self, s: &ast::Stmt) -> hir::Stmt {
        let loc = s.loc;
        let kind = match &s.kind {
            ast::StmtKind::Compound(b) => return self.block(b, true),
            ast::StmtKind::Expr(None) => StmtKind::Empty,
            ast::StmtKind::Expr(Some(e)) => {
                let x = self.expr(e);
                let x = self.rvalue_or_void(x);
                if matches!(x.kind, hir::ExprKind::Cmp(..) | hir::ExprKind::Binary(..) | hir::ExprKind::Unary(..)) {
                    self.warn(e.loc, "the result of this expression is not used");
                }
                StmtKind::Expr(x)
            }
            ast::StmtKind::If(c, a, b) => {
                let c = self.cond(c);
                let a = self.scoped_stmt(a);
                let b = b.as_ref().map(|b| Box::new(self.scoped_stmt(b)));
                StmtKind::If(c, Box::new(a), b)
            }
            ast::StmtKind::While(c, body) => {
                let c = self.cond(c);
                let body = self.loop_body(body);
                StmtKind::While(c, Box::new(body))
            }
            ast::StmtKind::DoWhile(body, c) => {
                let body = self.loop_body(body);
                let c = self.cond(c);
                StmtKind::DoWhile(Box::new(body), c)
            }
            ast::StmtKind::For(init, c, step, body) => {
                self.push_scope();
                let init = match init.as_deref() {
                    None => None,
                    Some(ast::ForInit::Decl(d)) => {
                        let mut v = Vec::new();
                        self.declaration(d, &mut v);
                        Some(Box::new(hir::Stmt { kind: StmtKind::Block(v), loc }))
                    }
                    Some(ast::ForInit::Expr(e)) => {
                        let x = self.expr(e);
                        let x = self.rvalue_or_void(x);
                        Some(Box::new(hir::Stmt { kind: StmtKind::Expr(x), loc }))
                    }
                };
                let c = c.as_ref().map(|c| self.cond(c));
                let step = step.as_ref().map(|e| {
                    let x = self.expr(e);
                    self.rvalue_or_void(x)
                });
                let body = self.loop_body(body);
                self.pop_scope();
                StmtKind::For(init, c, step, Box::new(body))
            }
            ast::StmtKind::Switch(c, body) => {
                let x = self.expr(c);
                let x = self.rvalue(x);
                if !self.types.is_integer(x.ty) {
                    self.error(c.loc, "statement requires expression of integer type");
                }
                let pt = self.promote(x.ty);
                let x = self.convert(x, pt);
                self.func.as_mut().unwrap().switches.push((Vec::new(), None, pt));
                self.func.as_mut().unwrap().breakable += 1;
                let body = self.scoped_stmt(body);
                self.func.as_mut().unwrap().breakable -= 1;
                let (cases, default, _) = self.func.as_mut().unwrap().switches.pop().unwrap();
                StmtKind::Switch(x, Box::new(body), cases, default)
            }
            ast::StmtKind::Case(v, hi, body) => {
                let lo_e = self.expr(v);
                let lo = self.eval_int(&lo_e);
                let hi_v = match hi {
                    Some(h) => {
                        let he = self.expr(h);
                        self.eval_int(&he)
                    }
                    None => lo,
                };
                let idx = self.func.as_ref().unwrap().next_case;
                match (lo, hi_v, self.func.as_ref().unwrap().switches.is_empty()) {
                    (_, _, true) => self.error(loc, "'case' statement not in switch statement"),
                    (Some(lo), Some(hi), false) => {
                        let st = self.func.as_ref().unwrap().switches.last().unwrap().2;
                        let (lo, hi) = (self.wrap_to(lo, st), self.wrap_to(hi, st));
                        let dup = self.func.as_ref().unwrap().switches.last().unwrap().0.iter().any(|&(a, b, _)| lo <= b && a <= hi);
                        if dup {
                            self.error(loc, format!("duplicate case value '{}'", lo));
                        }
                        let f = self.func.as_mut().unwrap();
                        f.switches.last_mut().unwrap().0.push((lo, hi, idx));
                        f.next_case += 1;
                    }
                    _ => self.error(loc, "case label does not reduce to an integer constant"),
                }
                let body = self.stmt(body);
                StmtKind::Block(vec![hir::Stmt { kind: StmtKind::CaseLabel(idx), loc }, body])
            }
            ast::StmtKind::Default(body) => {
                let idx = self.func.as_ref().unwrap().next_case;
                let f = self.func.as_mut().unwrap();
                if f.switches.is_empty() {
                    self.error(loc, "'default' statement not in switch statement");
                } else {
                    if f.switches.last().unwrap().1.is_some() {
                        self.error(loc, "multiple default labels in one switch");
                    }
                    let f = self.func.as_mut().unwrap();
                    f.switches.last_mut().unwrap().1 = Some(idx);
                    f.next_case += 1;
                }
                let body = self.stmt(body);
                StmtKind::Block(vec![hir::Stmt { kind: StmtKind::CaseLabel(idx), loc }, body])
            }
            ast::StmtKind::Labeled(l, body) => {
                let f = self.func.as_mut().unwrap();
                if !f.labels_defined.insert(l.clone()) {
                    self.error(loc, format!("redefinition of label '{}'", l));
                }
                let body = self.stmt(body);
                StmtKind::Block(vec![hir::Stmt { kind: StmtKind::Label(l.clone()), loc }, body])
            }
            ast::StmtKind::Goto(l) => {
                self.func.as_mut().unwrap().labels_used.push((l.clone(), loc));
                StmtKind::Goto(l.clone())
            }
            ast::StmtKind::GotoExpr(_) => {
                self.error(loc, "computed goto is not supported");
                StmtKind::Empty
            }
            ast::StmtKind::Continue => {
                if self.func.as_ref().unwrap().loops == 0 {
                    self.error(loc, "'continue' statement not in loop statement");
                }
                StmtKind::Continue
            }
            ast::StmtKind::Break => {
                if self.func.as_ref().unwrap().breakable == 0 {
                    self.error(loc, "'break' statement not in loop or switch statement");
                }
                StmtKind::Break
            }
            ast::StmtKind::Return(e) => {
                let ret = self.func.as_ref().unwrap().ret;
                match e {
                    None => {
                        if !self.types.is_void(ret) {
                            self.warn(loc, "non-void function should return a value");
                        }
                        StmtKind::Return(None)
                    }
                    Some(e) => {
                        let x = self.expr(e);
                        if self.types.is_void(ret) {
                            let x = self.rvalue_or_void(x);
                            if !self.types.is_void(x.ty) {
                                self.warn(loc, "void function should not return a value");
                            }
                            StmtKind::Expr(x)
                        } else {
                            let x = self.rvalue(x);
                            let x = self.assign_convert(x, ret, loc, "return");
                            StmtKind::Return(Some(x))
                        }
                    }
                }
            }
            ast::StmtKind::Asm(text) => StmtKind::Asm(self.assembly(text, loc)),
            ast::StmtKind::Pragma(p) => {
                self.pragma(p, loc);
                StmtKind::Empty
            }
        };
        hir::Stmt { kind, loc }
    }

    /// Finds what the operands of assembly name: static variables and
    /// functions, which have symbols of their own, and enumeration constants.
    fn assembly(&mut self, text: &str, loc: Loc) -> hir::Assembly {
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let mut out = vec![];
        let mut plain = String::new();
        for line in text.split_inclusive('\n') {
            let code = line.find(';').unwrap_or(line.len());
            // The first word is an instruction, a directive or a label.
            let mut k = line.len() - line.trim_start().len();
            k += line[k..].find(char::is_whitespace).unwrap_or(line.len() - k);
            plain.push_str(&line[..k]);
            while k < line.len() {
                let rest = &line[k..];
                let c = rest.chars().next().unwrap();
                if k >= code {
                    plain.push_str(rest);
                    break;
                }
                let n = if c == '"' {
                    rest[1..].find('"').map_or(rest.len(), |e| e + 2)
                } else if word(c) || c == '$' || c == '.' {
                    1 + rest[1..].find(|c| !word(c)).unwrap_or(rest.len() - 1)
                } else {
                    c.len_utf8()
                };
                let name = &rest[..n];
                k += n;
                let register = matches!(name, "a" | "x" | "y" | "s" | "A" | "X" | "Y" | "S");
                match self.lookup(name).filter(|_| !register) {
                    Some(Sym::Global(g)) if self.globals[g.0 as usize].linkage != hir::Linkage::External => {
                        out.push(hir::AsmPart::Text(std::mem::take(&mut plain)));
                        out.push(hir::AsmPart::Symbol(g));
                    }
                    Some(Sym::EnumConst(v, _)) => plain.push_str(&v.to_string()),
                    Some(Sym::Local(_)) => {
                        self.error(loc, format!("assembly cannot use '{name}', which has no fixed address: make it static or global"));
                    }
                    _ => plain.push_str(name),
                }
            }
        }
        out.push(hir::AsmPart::Text(plain));
        out
    }

    fn scoped_stmt(&mut self, s: &ast::Stmt) -> hir::Stmt {
        self.push_scope();
        let r = self.stmt(s);
        self.pop_scope();
        r
    }

    fn loop_body(&mut self, s: &ast::Stmt) -> hir::Stmt {
        let f = self.func.as_mut().unwrap();
        f.loops += 1;
        f.breakable += 1;
        let r = self.scoped_stmt(s);
        let f = self.func.as_mut().unwrap();
        f.loops -= 1;
        f.breakable -= 1;
        r
    }

    /// Wraps a constant to the range of an integer type.
    pub(crate) fn wrap_to(&self, v: i64, t: Ty) -> i64 {
        let bits = self.types.bits(t);
        if bits >= 64 {
            return v;
        }
        let m = (1i128 << bits) - 1;
        let u = (v as i128) & m;
        if self.types.is_signed(t) && u >> (bits - 1) != 0 {
            (u - (1i128 << bits)) as i64
        } else {
            u as i64
        }
    }
}

impl hir::Global {
    fn linkage_matches(&self, l: Linkage) -> bool {
        // An internal (static) global and an external one with the same name
        // are different objects in C only in pathological cases; merge by
        // name, keeping the first linkage.
        let _ = l;
        true
    }
}

/// Section for a defined object: const without relocations to RAM → ROM.
pub(crate) fn section_for(types: &Types, ty: Ty, has_nonzero: bool) -> Section {
    if types.is_const(ty) || array_elem_const(types, ty) {
        Section::Rodata
    } else if has_nonzero {
        Section::Data
    } else {
        Section::Bss
    }
}

fn array_elem_const(types: &Types, ty: Ty) -> bool {
    match types.kind(ty) {
        TyKind::Array(e, _) => types.is_const(*e) || array_elem_const(types, *e),
        _ => false,
    }
}
