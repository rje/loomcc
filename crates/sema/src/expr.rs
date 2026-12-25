//! Expressions: name resolution, conversions, operator typing.

use crate::check::{Checker, Sym};
use crate::hir::{self, BinOp, CmpOp, ExprKind, UnOp};
use crate::init::ConstVal;
use crate::types::*;
use loomcc_parse::ast::{self, BinaryOp, UnaryOp};
use loomcc_pp::Loc;

fn mk(kind: ExprKind, ty: Ty, loc: Loc) -> hir::Expr {
    hir::Expr { kind, ty, loc }
}

impl Checker {
    // ------------------------------------------------------------------ conversions

    /// Integer promotion.
    pub(crate) fn promote(&mut self, t: Ty) -> Ty {
        match self.types.kind(t).clone() {
            TyKind::Bool | TyKind::Enum(_) => Types::INT,
            TyKind::Int(k) => match k {
                IntKind::Char | IntKind::SChar | IntKind::UChar | IntKind::Short => Types::INT,
                // unsigned short does not fit a 16-bit int.
                IntKind::UShort => Types::UINT,
                _ => self.types.unqual(t),
            },
            _ => self.types.unqual(t),
        }
    }

    /// Usual arithmetic conversions: the common type.
    pub(crate) fn usual(&mut self, a: Ty, b: Ty) -> Ty {
        if self.types.is_float(a) || self.types.is_float(b) {
            let rank = |t: &Types, x: Ty| match t.kind(x) {
                TyKind::Float(FloatKind::LongDouble) => 3,
                TyKind::Float(FloatKind::Double) => 2,
                TyKind::Float(FloatKind::Float) => 1,
                _ => 0,
            };
            return if rank(&self.types, a) >= rank(&self.types, b) { self.types.unqual(a) } else { self.types.unqual(b) };
        }
        let a = self.promote(a);
        let b = self.promote(b);
        if a == b {
            return a;
        }
        let (ka, kb) = (self.types.int_kind(a).unwrap(), self.types.int_kind(b).unwrap());
        if ka.is_signed() == kb.is_signed() {
            return if ka.rank() >= kb.rank() { a } else { b };
        }
        let (u, s, ku, ks) = if ka.is_signed() { (b, a, kb, ka) } else { (a, b, ka, kb) };
        if ku.rank() >= ks.rank() {
            return u;
        }
        if self.types.size(s) > self.types.size(u) {
            return s;
        }
        self.types.intern(TyKind::Int(ks.to_unsigned()), 0)
    }

    /// Lvalue conversion: arrays and functions decay, other lvalues are read
    /// (the type loses its qualifiers).
    pub(crate) fn rvalue(&mut self, e: hir::Expr) -> hir::Expr {
        match self.types.kind(e.ty).clone() {
            TyKind::Array(elem, _) => {
                self.mark_address_taken(&e);
                let p = self.types.ptr(elem);
                let loc = e.loc;
                mk(ExprKind::AddrOf(Box::new(e)), p, loc)
            }
            TyKind::Func(_) => {
                self.mark_address_taken(&e);
                let p = self.types.ptr(e.ty);
                let loc = e.loc;
                mk(ExprKind::AddrOf(Box::new(e)), p, loc)
            }
            _ => {
                let t = self.types.unqual(e.ty);
                if let ExprKind::Global(g) = e.kind {
                    match self.constants.get(&g) {
                        Some(ConstVal::Int(v)) => return mk(ExprKind::IntConst(*v), t, e.loc),
                        Some(ConstVal::Float(v)) => return mk(ExprKind::FloatConst(*v), t, e.loc),
                        _ => {}
                    }
                }
                if t != e.ty && e.is_lvalue() {
                    // Keep the lvalue node (the IR reads it); record the
                    // unqualified value type on a no-op cast only when the
                    // node's own type must stay (volatile reads keep the
                    // qualifier for the IR to see).
                    return e;
                }
                e
            }
        }
    }

    pub(crate) fn rvalue_or_void(&mut self, e: hir::Expr) -> hir::Expr {
        if self.types.is_void(e.ty) {
            e
        } else {
            self.rvalue(e)
        }
    }

    pub(crate) fn mark_address_taken(&mut self, e: &hir::Expr) {
        match &e.kind {
            ExprKind::Local(l) => {
                if let Some(f) = self.func.as_mut() {
                    f.locals[l.0 as usize].address_taken = true;
                }
            }
            ExprKind::Global(g) => {
                self.globals[g.0 as usize].address_taken = true;
            }
            ExprKind::Member(inner, _) | ExprKind::BitField(inner, ..) => self.mark_address_taken(inner),
            ExprKind::CompoundLiteral(l, _) => {
                if let Some(f) = self.func.as_mut() {
                    f.locals[l.0 as usize].address_taken = true;
                }
            }
            _ => {}
        }
    }

    /// Converts an rvalue to `to` (inserting a Cast when the unqualified
    /// types differ).
    pub(crate) fn convert(&mut self, e: hir::Expr, to: Ty) -> hir::Expr {
        let to = self.types.unqual(to);
        let from = self.types.unqual(e.ty);
        if from == to {
            return e;
        }
        // Fold constant integer conversions right away.
        if let ExprKind::IntConst(v) = e.kind {
            if self.types.is_integer(to) {
                let w = if matches!(self.types.kind(to), TyKind::Bool) { (v != 0) as i64 } else { self.wrap_to(v, to) };
                return mk(ExprKind::IntConst(w), to, e.loc);
            }
        }
        let (loc, real) = (e.loc, self.types.is_float(from) && !self.types.is_float(to));
        let e = mk(ExprKind::Cast(Box::new(e)), to, loc);
        if real {
            self.folded(e)
        } else {
            e
        }
    }

    /// What is made of constant floating-point numbers is a constant: the CPU
    /// has none.
    fn folded(&self, e: hir::Expr) -> hir::Expr {
        match self.eval_int(&e) {
            Some(v) => mk(ExprKind::IntConst(v), e.ty, e.loc),
            None => e,
        }
    }

    pub(crate) fn is_null_constant(&self, e: &hir::Expr) -> bool {
        let e = match &e.kind {
            ExprKind::Cast(inner) if self.types.pointee(e.ty).is_some_and(|p| self.types.is_void(p)) => inner,
            _ => e,
        };
        self.types.is_integer(e.ty) && self.eval_int(e) == Some(0)
    }

    /// Conversion as if by assignment (arguments, returns, initialisers).
    pub(crate) fn assign_convert(&mut self, e: hir::Expr, to: Ty, loc: Loc, what: &str) -> hir::Expr {
        let tu = self.types.unqual(to);
        let fu = self.types.unqual(e.ty);
        if self.types.is_arith(tu) && self.types.is_arith(fu) {
            if let (ExprKind::IntConst(v), true) = (&e.kind, self.types.is_integer(tu) && !matches!(self.types.kind(tu), TyKind::Bool)) {
                let w = self.wrap_to(*v, tu);
                // A negative value into an unsigned type is idiomatic (-1u);
                // flag values that change within the signedness.
                let fits_unsigned = !self.types.is_signed(tu) && (*v as u64 & crate::expr::mask(self.types.bits(tu))) as i64 == w;
                if w != *v && !(fits_unsigned && *v < 0 && *v >= -(1i64 << (self.types.bits(tu) - 1))) && self.types.is_signed(tu) {
                    self.warn(
                        loc,
                        format!(
                            "implicit conversion from '{}' to '{}' changes value from {} to {} (overflow)",
                            self.types.display(fu),
                            self.types.display(tu),
                            v,
                            w
                        ),
                    );
                }
            }
            return self.convert(e, to);
        }
        if self.types.is_ptr(tu) {
            if self.types.is_ptr(fu) {
                let (pt, pf) = (self.types.pointee(tu).unwrap(), self.types.pointee(fu).unwrap());
                let void_either = self.types.is_void(pt) || self.types.is_void(pf);
                let int_size = |t: &Types, p| t.is_integer(p).then(|| t.size(p));
                if !void_either
                    && !self.types.compatible_unqual(pt, pf)
                    && int_size(&self.types, pt).is_some()
                    && int_size(&self.types, pt) == int_size(&self.types, pf)
                {
                    self.warn(
                        loc,
                        format!(
                            "pointer types in {} differ in signedness ('{}' from '{}') [-Wpointer-sign]",
                            what,
                            self.types.display(tu),
                            self.types.display(fu)
                        ),
                    );
                } else if !void_either && !self.types.compatible_unqual(pt, pf) {
                    self.warn(loc, format!("incompatible pointer types in {} ('{}' from '{}')", what, self.types.display(tu), self.types.display(fu)));
                } else if self.types.quals(pf) & !self.types.quals(pt) & (Q_CONST | Q_VOLATILE) != 0 {
                    self.warn(loc, format!("{} discards qualifiers from pointer target type", what));
                }
                return self.convert(e, to);
            }
            if self.is_null_constant(&e) {
                return self.convert(e, to);
            }
            if self.types.is_integer(fu) {
                self.warn(loc, format!("{} makes pointer from integer without a cast", what));
                return self.convert(e, to);
            }
        }
        if self.types.is_integer(tu) && self.types.is_ptr(fu) {
            if matches!(self.types.kind(tu), TyKind::Bool) {
                return self.convert(e, to);
            }
            self.warn(loc, format!("{} makes integer from pointer without a cast", what));
            return self.convert(e, to);
        }
        if self.types.is_record(tu) && self.types.compatible_unqual(tu, fu) {
            return e;
        }
        self.error(loc, format!("incompatible types in {} ('{}' from '{}')", what, self.types.display(tu), self.types.display(fu)));
        e
    }

    fn arith_operands(&mut self, a: hir::Expr, b: hir::Expr) -> (hir::Expr, hir::Expr, Ty) {
        let t = self.usual(a.ty, b.ty);
        let a = self.convert(a, t);
        let b = self.convert(b, t);
        (a, b, t)
    }

    // ------------------------------------------------------------------ expressions

    pub fn expr(&mut self, e: &ast::Expr) -> hir::Expr {
        let loc = e.loc;
        match &e.kind {
            ast::ExprKind::Ident(n) => self.ident(n, loc),
            ast::ExprKind::Number(s) => self.number(s, loc),
            ast::ExprKind::Char(s) => match loomcc_pp::expr::char_value(s) {
                Ok((v, prefix)) => {
                    let ty = match prefix.as_str() {
                        "" => Types::INT,
                        "u8" => Types::UCHAR,
                        "u" => Types::USHORT,
                        "U" => Types::ULONG,
                        _ => Types::USHORT, // L: wchar_t
                    };
                    let v = if prefix.is_empty() { self.wrap_to(v, Types::INT) } else { v };
                    mk(ExprKind::IntConst(v), ty, loc)
                }
                Err(m) => {
                    self.error(loc, m);
                    mk(ExprKind::IntConst(0), Types::INT, loc)
                }
            },
            ast::ExprKind::Str(parts) => self.string_literal(parts, loc),
            ast::ExprKind::Unary(op, a) => self.unary(*op, a, loc),
            ast::ExprKind::Binary(op, a, b) => self.binary(*op, a, b, loc),
            ast::ExprKind::Assign(op, a, b) => self.assign(*op, a, b, loc),
            ast::ExprKind::Cond(c, a, b) => self.conditional(c, a, b, loc),
            ast::ExprKind::Comma(a, b) => {
                let a = self.expr(a);
                let a = self.rvalue_or_void(a);
                let b = self.expr(b);
                let b = self.rvalue_or_void(b);
                let t = b.ty;
                mk(ExprKind::Comma(Box::new(a), Box::new(b)), t, loc)
            }
            ast::ExprKind::Call(f, args) => self.call(f, args, loc),
            ast::ExprKind::Index(a, i) => {
                let past_end = std::mem::take(&mut self.under_address_of);
                let a = self.expr(a);
                let i = self.expr(i);
                let a = self.rvalue(a);
                let i = self.rvalue(i);
                self.under_address_of = past_end;
                // Either operand may be the pointer.
                let (p, i) = if self.types.is_ptr(a.ty) { (a, i) } else { (i, a) };
                if !self.types.is_ptr(p.ty) || !self.types.is_integer(i.ty) {
                    self.error(loc, "subscripted value is not an array or pointer");
                    return mk(ExprKind::IntConst(0), Types::INT, loc);
                }
                self.index_in_array(&p, &i, loc);
                self.under_address_of = false;
                let sum = self.ptr_add(p, i, false, loc);
                self.deref(sum, loc)
            }
            ast::ExprKind::Member(a, name, arrow) => {
                let a = self.expr(a);
                let obj = if *arrow {
                    let a = self.rvalue(a);
                    if !self.types.is_ptr(a.ty) {
                        self.error(loc, format!("member reference type '{}' is not a pointer", self.types.display(a.ty)));
                        return mk(ExprKind::IntConst(0), Types::INT, loc);
                    }
                    self.deref(a, loc)
                } else {
                    a
                };
                self.member(obj, name, loc)
            }
            ast::ExprKind::Cast(t, a) => {
                let to = self.type_name(t);
                let a = self.expr(a);
                let a = self.rvalue_or_void(a);
                if self.types.is_void(to) {
                    return mk(ExprKind::Cast(Box::new(a)), Types::VOID, loc);
                }
                if !self.types.is_scalar(to) {
                    if self.types.is_record(to) && self.types.compatible_unqual(to, a.ty) {
                        return a;
                    }
                    self.error(loc, format!("cast to non-scalar type '{}'", self.types.display(to)));
                    return a;
                }
                if !self.types.is_scalar(a.ty) {
                    self.error(loc, format!("cannot cast from '{}'", self.types.display(a.ty)));
                    return mk(ExprKind::IntConst(0), to, loc);
                }
                let tu = self.types.unqual(to);
                if tu == self.types.unqual(a.ty) {
                    // Keep an explicit node so the value is not an lvalue.
                    return mk(ExprKind::Cast(Box::new(a)), tu, loc);
                }
                self.convert(a, tu)
            }
            ast::ExprKind::SizeofExpr(a) => {
                let a = self.expr(a);
                if matches!(a.kind, ExprKind::BitField(..)) {
                    self.error(loc, "invalid application of 'sizeof' to a bit-field");
                }
                self.sizeof(a.ty, loc)
            }
            ast::ExprKind::SizeofType(t) => {
                let ty = self.type_name(t);
                self.sizeof(ty, loc)
            }
            ast::ExprKind::AlignofType(t) => {
                let ty = self.type_name(t);
                let a = self.types.align(ty) as i64;
                mk(ExprKind::IntConst(a), Types::UINT, loc)
            }
            ast::ExprKind::AlignofExpr(a) => {
                let a = self.expr(a);
                let v = self.types.align(a.ty) as i64;
                mk(ExprKind::IntConst(v), Types::UINT, loc)
            }
            ast::ExprKind::CompoundLiteral(t, items) => {
                let mut ty = self.type_name(t);
                let init = ast::Initializer::List(items.clone(), loc);
                if let TyKind::Array(e, None) = self.types.kind(ty).clone() {
                    let n = self.array_len_from_init(e, &init);
                    ty = self.types.array(e, Some(n));
                }
                if self.at_file_scope() {
                    // File-scope compound literal: a static object.
                    self.string_count += 1;
                    let name = format!(".compound.{}", self.string_count);
                    let gid = self.declare_global(&name, ty, hir::Linkage::Internal, false, loc);
                    self.globals[gid.0 as usize].defined = true;
                    self.static_initializer(gid, &init);
                    return mk(ExprKind::Global(gid), ty, loc);
                }
                let lid = self.new_local("", ty, false, loc);
                let stmts = self.local_initializer(lid, ty, &init, loc);
                mk(ExprKind::CompoundLiteral(lid, stmts), ty, loc)
            }
            ast::ExprKind::Generic(c, assocs) => {
                let c = self.expr(c);
                let c = self.rvalue(c);
                let ct = self.types.unqual(c.ty);
                let (mut default, mut chosen) = (None, None);
                let mut seen: Vec<Ty> = Vec::new();
                for (t, e) in assocs {
                    match t {
                        None if default.is_some() => self.error(e.loc, "a second 'default' in '_Generic'"),
                        None => default = Some(e),
                        Some(t) => {
                            let ty = self.type_name(t);
                            // 6.5.1.1p2.
                            if !self.types.is_complete(ty) {
                                self.error(e.loc, format!("incomplete type '{}' in '_Generic'", self.types.display(ty)));
                            }
                            if seen.iter().any(|s| self.types.compatible(*s, ty)) {
                                self.error(e.loc, format!("type '{}' is compatible with an earlier one in '_Generic'", self.types.display(ty)));
                            }
                            seen.push(ty);
                            if chosen.is_none() && self.types.compatible(ct, ty) {
                                chosen = Some(e);
                            }
                        }
                    }
                }
                match chosen.or(default) {
                    Some(e) => self.expr(e),
                    None => {
                        self.error(loc, "controlling expression type not compatible with any generic association");
                        mk(ExprKind::IntConst(0), Types::INT, loc)
                    }
                }
            }
            ast::ExprKind::StmtExpr(b) => {
                if self.func.is_none() {
                    self.error(loc, "statement expression outside a function");
                    return mk(ExprKind::IntConst(0), Types::INT, loc);
                }
                self.push_scope();
                let mut stmts = Vec::new();
                let mut last: Option<hir::Expr> = None;
                let n = b.items.len();
                for (i, item) in b.items.iter().enumerate() {
                    match item {
                        ast::BlockItem::Decl(d) => self.declaration(d, &mut stmts),
                        ast::BlockItem::StaticAssert(s) => self.static_assert(s),
                        ast::BlockItem::Stmt(s) => {
                            if i + 1 == n {
                                if let ast::StmtKind::Expr(Some(e)) = &s.kind {
                                    let x = self.expr(e);
                                    last = Some(self.rvalue_or_void(x));
                                    continue;
                                }
                            }
                            let st = self.stmt(s);
                            stmts.push(st);
                        }
                    }
                }
                self.pop_scope();
                let ty = last.as_ref().map_or(Types::VOID, |e| e.ty);
                mk(ExprKind::StmtExpr(stmts, last.map(Box::new)), ty, loc)
            }
            ast::ExprKind::Offsetof(t, ds) => {
                let mut ty = self.type_name(t);
                let mut off: i64 = 0;
                for d in ds {
                    match d {
                        ast::Designator::Field(n, l) => match self.types.find_field(ty, n) {
                            Some((o, f)) => {
                                if f.bits.is_some() {
                                    self.error(*l, format!("the bit-field '{n}' has no offset"));
                                }
                                off += o as i64;
                                ty = f.ty;
                            }
                            None => {
                                self.error(*l, format!("no member named '{}'", n));
                                break;
                            }
                        },
                        ast::Designator::Index(e) => {
                            let x = self.expr(e);
                            let i = self.eval_int(&x).unwrap_or(0);
                            let el = self.types.elem(ty).unwrap_or(Types::CHAR);
                            off += i * self.types.size(el) as i64;
                            ty = el;
                        }
                        ast::Designator::Range(..) => {}
                    }
                }
                mk(ExprKind::IntConst(off), Types::UINT, loc)
            }
            ast::ExprKind::VaArg(ap, t) => {
                let ap = self.expr(ap);
                let ty = self.type_name(t);
                if !self.is_va_list(&ap) {
                    self.error(loc, "first argument to 'va_arg' is not a va_list");
                    return mk(ExprKind::IntConst(0), Types::INT, loc);
                }
                if self.types.is_integer(ty) && self.types.size(ty) < 2 {
                    let d = self.types.display(ty);
                    self.diags.push(loomcc_pp::Diag::warning(loc, format!("'{d}' is promoted to 'int' when passed through '...'; va_arg should read an int")));
                }
                mk(ExprKind::VaArg(Box::new(ap)), ty, loc)
            }
        }
    }

    fn sizeof(&mut self, ty: Ty, loc: Loc) -> hir::Expr {
        if self.types.is_void(ty) {
            // 6.5.3.4p1; GNU gives 1.
            self.warn(loc, "invalid application of 'sizeof' to a void type");
        }
        if !self.types.is_complete(ty) && !self.types.is_void(ty) {
            self.error(loc, format!("invalid application of 'sizeof' to an incomplete type '{}'", self.types.display(ty)));
        }
        if self.types.is_func(ty) {
            self.error(loc, "invalid application of 'sizeof' to a function type");
        }
        let s = self.types.size(ty) as i64;
        mk(ExprKind::IntConst(s), Types::UINT, loc)
    }

    fn ident(&mut self, n: &str, loc: Loc) -> hir::Expr {
        match self.lookup(n) {
            Some(Sym::Local(l)) => {
                let ty = self.func.as_ref().unwrap().locals[l.0 as usize].ty;
                mk(ExprKind::Local(l), ty, loc)
            }
            Some(Sym::Global(g)) => {
                let ty = self.globals[g.0 as usize].ty;
                mk(ExprKind::Global(g), ty, loc)
            }
            Some(Sym::EnumConst(v, t)) => mk(ExprKind::IntConst(v), t, loc),
            Some(Sym::Typedef(_)) => {
                self.error(loc, format!("unexpected type name '{}': expected expression", n));
                mk(ExprKind::IntConst(0), Types::INT, loc)
            }
            None => {
                if n == "__func__" || n == "__FUNCTION__" {
                    let name = self.func.as_ref().map(|f| f.name.clone()).unwrap_or_default();
                    let mut s = self.string_literal(&[format!("\"{}\"", name)], loc);
                    // 6.4.2.2: an array of `const char`, unlike a string.
                    let c = self.types.with_quals(Types::CHAR, Q_CONST);
                    s.ty = self.types.array(c, Some(name.len() as u64 + 1));
                    return s;
                }
                // C23's, if the program has none of its own.
                match n {
                    "true" | "false" => return mk(ExprKind::IntConst((n == "true") as i64), Types::INT, loc),
                    "nullptr" => {
                        let t = self.types.ptr(Types::VOID);
                        return self.convert(mk(ExprKind::IntConst(0), Types::INT, loc), t);
                    }
                    _ => {}
                }
                // Builtins that behave like functions.
                if n.starts_with("__builtin_") {
                    let ft = self.types.func(FuncSig { ret: Types::INT, params: vec![], variadic: true, proto: false });
                    let gid = self.declare_global(n, ft, hir::Linkage::External, true, loc);
                    return mk(ExprKind::Global(gid), ft, loc);
                }
                self.error(loc, format!("use of undeclared identifier '{}'", n));
                mk(ExprKind::IntConst(0), Types::INT, loc)
            }
        }
    }

    fn number(&mut self, s: &str, loc: Loc) -> hir::Expr {
        if let Some((v, suffix)) = loomcc_pp::expr::parse_integer_literal(s) {
            let lower = suffix.to_ascii_lowercase();
            let u = lower.contains('u');
            let longs = lower.matches('l').count();
            let decimal = !(s.starts_with('0') && s.len() > 1);
            // Candidate types in order (C17 6.4.4.1).
            let mut cands: Vec<Ty> = Vec::new();
            let push_signed = |c: &mut Vec<Ty>, t: Ty| c.push(t);
            match (longs, u) {
                (0, false) => {
                    push_signed(&mut cands, Types::INT);
                    if !decimal {
                        cands.push(Types::UINT);
                    }
                    cands.push(Types::LONG);
                    if !decimal {
                        cands.push(Types::ULONG);
                    }
                    cands.push(Types::LLONG);
                    cands.push(Types::ULLONG);
                }
                (0, true) => cands.extend([Types::UINT, Types::ULONG, Types::ULLONG]),
                (1, false) => {
                    cands.push(Types::LONG);
                    if !decimal {
                        cands.push(Types::ULONG);
                    }
                    cands.push(Types::LLONG);
                    cands.push(Types::ULLONG);
                }
                (1, true) => cands.extend([Types::ULONG, Types::ULLONG]),
                (_, false) => cands.extend([Types::LLONG, Types::ULLONG]),
                (_, true) => cands.push(Types::ULLONG),
            }
            for t in cands {
                let bits = self.types.bits(t);
                let max: u64 = if self.types.is_signed(t) {
                    (1u64 << (bits - 1)) - 1
                } else if bits == 64 {
                    u64::MAX
                } else {
                    (1u64 << bits) - 1
                };
                if v <= max {
                    return mk(ExprKind::IntConst(v as i64), t, loc);
                }
            }
            self.warn(loc, "integer constant is too large for its type");
            return mk(ExprKind::IntConst(v as i64), Types::ULLONG, loc);
        }
        // Floating constant.
        let lower = s.to_ascii_lowercase();
        let (body, ty) = if lower.ends_with('f') && !lower.starts_with("0x") || (lower.starts_with("0x") && lower.ends_with('f') && lower.contains('p')) {
            (&s[..s.len() - 1], Types::FLOAT)
        } else if lower.ends_with('l') {
            (&s[..s.len() - 1], Types::LDOUBLE)
        } else {
            (s, Types::DOUBLE)
        };
        let v = if body.to_ascii_lowercase().starts_with("0x") { parse_hex_float(body) } else { body.parse::<f64>().ok() };
        match v {
            Some(v) => mk(ExprKind::FloatConst(v), ty, loc),
            None => {
                self.error(loc, format!("invalid numeric constant '{}'", s));
                mk(ExprKind::IntConst(0), Types::INT, loc)
            }
        }
    }

    /// A `va_list` object (`char *`, as in 816-tcc's <stdarg.h>).
    fn is_va_list(&mut self, e: &hir::Expr) -> bool {
        e.is_lvalue() && self.types.pointee(e.ty).is_some_and(|t| self.types.unqual(t) == Types::CHAR)
    }

    pub(crate) fn string_literal(&mut self, parts: &[String], loc: Loc) -> hir::Expr {
        // Concatenate; the prefix of any part holds for all.
        let quote = |p: &str| p.find('"').unwrap_or(0);
        let prefix = parts.iter().map(|p| &p[..quote(p)]).rfind(|pre| !pre.is_empty() && *pre != "u8").unwrap_or("");
        let mut kinds = parts.iter().map(|p| &p[..quote(p)]).filter(|pre| !pre.is_empty());
        let first = kinds.next();
        if kinds.any(|k| Some(k) != first) {
            self.error(loc, "string literals of different kinds side by side");
        }
        let mut units: Vec<u32> = Vec::new();
        for p in parts {
            match loomcc_pp::expr::decode_escapes(&p[quote(p) + 1..p.len() - 1], !prefix.is_empty()) {
                Ok(u) => units.extend(u),
                Err(m) => self.error(loc, m),
            }
        }
        let (elem, width) = match prefix {
            "" => (Types::CHAR, 1),
            "u" | "L" => (Types::USHORT, 2),
            _ => (Types::ULONG, 4),
        };
        let mut bytes = Vec::new();
        if width == 1 {
            for u in &units {
                bytes.push(*u as u8);
            }
            bytes.push(0);
        } else {
            for &u in &units {
                let mut utf16 = [0u16; 2];
                match char::from_u32(u) {
                    Some(c) if width == 2 => c.encode_utf16(&mut utf16).iter().for_each(|w| bytes.extend(w.to_le_bytes())),
                    _ => bytes.extend(&u.to_le_bytes()[..width]),
                }
            }
            bytes.extend(std::iter::repeat_n(0, width));
        }
        let n = bytes.len() as u64 / width as u64;
        let ty = self.types.array(elem, Some(n));
        self.string_count += 1;
        let name = format!(".str.{}", self.string_count);
        let gid = self.declare_global(&name, ty, hir::Linkage::Internal, false, loc);
        let g = &mut self.globals[gid.0 as usize];
        g.defined = true;
        g.init = Some(hir::StaticInit { bytes, relocs: vec![] });
        g.section = hir::Section::Rodata;
        mk(ExprKind::Str(gid), ty, loc)
    }

    /// Warns about `a[9]` where `a` has 9 elements or fewer. (`&a[9]` may be
    /// where the array ends; one element may stand for a struct's open end.)
    fn index_in_array(&mut self, p: &hir::Expr, i: &hir::Expr, loc: Loc) {
        let ExprKind::AddrOf(o) = &p.kind else { return };
        let TyKind::Array(_, Some(n)) = *self.types.kind(o.ty) else { return };
        let Some(k) = self.int_const(i) else { return };
        let open_end = matches!(o.kind, ExprKind::Member(..)) && n <= 1;
        if (k < 0 || k as u64 >= n + self.under_address_of as u64) && !open_end {
            self.warn(loc, format!("index {k} is outside the array, which has {n} element{}", if n == 1 { "" } else { "s" }));
        }
    }

    pub(crate) fn deref(&mut self, p: hir::Expr, loc: Loc) -> hir::Expr {
        match self.types.pointee(p.ty) {
            Some(t) => {
                if self.types.is_void(t) {
                    // Allowed (e.g. `*(void*)p` in a discarded context), but
                    // the result is not usable as a value.
                }
                // `*&x` → x
                if let ExprKind::AddrOf(inner) = &p.kind {
                    if inner.is_lvalue() && self.types.unqual(inner.ty) == self.types.unqual(t) {
                        let mut x = (**inner).clone();
                        x.ty = t;
                        return x;
                    }
                }
                mk(ExprKind::Deref(Box::new(p)), t, loc)
            }
            None => {
                self.error(loc, format!("indirection requires pointer operand ('{}' invalid)", self.types.display(p.ty)));
                mk(ExprKind::IntConst(0), Types::INT, loc)
            }
        }
    }

    fn member(&mut self, obj: hir::Expr, name: &str, loc: Loc) -> hir::Expr {
        if !self.types.is_record(obj.ty) {
            self.error(loc, format!("member reference base type '{}' is not a structure or union", self.types.display(obj.ty)));
            return mk(ExprKind::IntConst(0), Types::INT, loc);
        }
        if !self.types.is_complete(obj.ty) {
            self.error(loc, format!("incomplete definition of type '{}'", self.types.display(obj.ty)));
            return mk(ExprKind::IntConst(0), Types::INT, loc);
        }
        let Some((off, f)) = self.types.find_field(obj.ty, name) else {
            self.error(loc, format!("no member named '{}' in '{}'", name, self.types.display(obj.ty)));
            return mk(ExprKind::IntConst(0), Types::INT, loc);
        };
        // The member inherits the object's qualifiers.
        let q = self.types.quals(obj.ty);
        let fty = self.types.with_quals(f.ty, q);
        let obj = if obj.is_lvalue() {
            obj
        } else {
            // A member of an rvalue struct (call result): materialise it.
            self.materialize(obj)
        };
        match f.bits {
            Some((bit, width, unit)) => {
                let signed = self.types.is_signed(f.ty);
                mk(ExprKind::BitField(Box::new(obj), off, bit, width, unit, signed), fty, loc)
            }
            None => {
                // Fold nested members into one offset.
                if let ExprKind::Member(inner, o2) = obj.kind {
                    return mk(ExprKind::Member(inner, o2 + off), fty, loc);
                }
                mk(ExprKind::Member(Box::new(obj), off), fty, loc)
            }
        }
    }

    /// Stores an rvalue aggregate in a temporary so it can be addressed.
    fn materialize(&mut self, e: hir::Expr) -> hir::Expr {
        let loc = e.loc;
        let ty = e.ty;
        if self.func.is_none() {
            // At file scope only the type is ever used (sizeof, typeof).
            return e;
        }
        let lid = self.new_local("", ty, false, loc);
        let target = mk(ExprKind::Local(lid), ty, loc);
        let assign = mk(ExprKind::Assign(Box::new(target), Box::new(e)), ty, loc);
        let st = hir::Stmt { kind: hir::StmtKind::Expr(assign), loc };
        mk(ExprKind::CompoundLiteral(lid, vec![st]), ty, loc)
    }

    pub(crate) fn ptr_add(&mut self, p: hir::Expr, i: hir::Expr, sub: bool, loc: Loc) -> hir::Expr {
        let pt = self.types.pointee(p.ty).unwrap();
        if !self.types.is_complete(pt) && !self.types.is_void(pt) {
            self.error(loc, format!("arithmetic on a pointer to an incomplete type '{}'", self.types.display(pt)));
        }
        if self.types.is_void(pt) || self.types.is_func(pt) {
            self.warn(loc, "arithmetic on a pointer to void or a function is a GNU extension");
        }
        let scale = if self.types.is_void(pt) || self.types.is_func(pt) { 1 } else { self.types.size(pt) };
        let it = self.promote(i.ty);
        let mut i = self.convert(i, it);
        if sub {
            let t = i.ty;
            i = self.fold_unary(UnOp::Neg, i, t, loc);
        }
        let ty = self.types.unqual(p.ty);
        // Fold constant offsets into address constants later; keep simple.
        mk(ExprKind::PtrAdd(Box::new(p), Box::new(i), scale), ty, loc)
    }

    fn fold_unary(&mut self, op: UnOp, a: hir::Expr, ty: Ty, loc: Loc) -> hir::Expr {
        if let ExprKind::IntConst(v) = a.kind {
            let r = match op {
                UnOp::Neg => v.wrapping_neg(),
                UnOp::BitNot => !v,
                UnOp::Not => (v == 0) as i64,
            };
            return mk(ExprKind::IntConst(self.wrap_to(r, ty)), ty, loc);
        }
        mk(ExprKind::Unary(op, Box::new(a)), ty, loc)
    }

    fn unary(&mut self, op: UnaryOp, a: &ast::Expr, loc: Loc) -> hir::Expr {
        match op {
            UnaryOp::AddrOf => {
                self.under_address_of = matches!(a.kind, ast::ExprKind::Index(..));
                let x = self.expr(a);
                if let ExprKind::BitField(..) = x.kind {
                    self.error(loc, "cannot take the address of a bit-field");
                }
                if let ExprKind::PtrAdd(p, ..) = &x.kind {
                    if matches!(&p.kind, ExprKind::AddrOf(o) if matches!(self.types.kind(o.ty), TyKind::Array(..))) {
                        self.warn(loc, "'&' before 'array + index' is not C; ignored, as 816-tcc does");
                        return x;
                    }
                }
                if !x.is_lvalue() && !self.types.is_func(x.ty) {
                    self.error(loc, "cannot take the address of an rvalue");
                    return x;
                }
                if let ExprKind::Local(l) = &x.kind {
                    if self.register_locals.contains(l) {
                        self.error(loc, "address of register variable requested");
                    }
                }
                self.mark_address_taken(&x);
                // &*p → p
                if let ExprKind::Deref(p) = x.kind {
                    let t = self.types.ptr(x.ty);
                    let mut p = *p;
                    p.ty = t;
                    return p;
                }
                let t = self.types.ptr(x.ty);
                mk(ExprKind::AddrOf(Box::new(x)), t, loc)
            }
            UnaryOp::Deref => {
                let x = self.expr(a);
                let x = self.rvalue(x);
                if self.types.pointee(x.ty).is_some_and(|t| self.types.is_func(t)) {
                    // *fp is the function designator; calls accept both.
                    let t = self.types.pointee(x.ty).unwrap();
                    return mk(ExprKind::Deref(Box::new(x)), t, loc);
                }
                self.deref(x, loc)
            }
            UnaryOp::Plus | UnaryOp::Neg | UnaryOp::BitNot => {
                let x = self.expr(a);
                let x = self.rvalue(x);
                let ok = if op == UnaryOp::BitNot { self.types.is_integer(x.ty) } else { self.types.is_arith(x.ty) };
                if !ok {
                    self.error(loc, format!("invalid argument type '{}' to unary expression", self.types.display(x.ty)));
                    return x;
                }
                let t = self.promote(x.ty);
                let x = self.convert(x, t);
                match op {
                    UnaryOp::Plus => {
                        if x.is_lvalue() {
                            let loc = x.loc;
                            return mk(ExprKind::Cast(Box::new(x)), t, loc);
                        }
                        x
                    }
                    UnaryOp::Neg => {
                        if let ExprKind::FloatConst(v) = x.kind {
                            return mk(ExprKind::FloatConst(-v), t, loc);
                        }
                        self.fold_unary(UnOp::Neg, x, t, loc)
                    }
                    _ => self.fold_unary(UnOp::BitNot, x, t, loc),
                }
            }
            UnaryOp::Not => {
                let x = self.expr(a);
                let x = self.rvalue(x);
                if !self.types.is_scalar(x.ty) {
                    self.error(loc, format!("invalid argument type '{}' to unary expression", self.types.display(x.ty)));
                    return mk(ExprKind::IntConst(0), Types::INT, loc);
                }
                if self.types.is_integer(x.ty) {
                    let t = self.promote(x.ty);
                    let x = self.convert(x, t);
                    return self.fold_unary(UnOp::Not, x, Types::INT, loc);
                }
                let real = self.types.is_float(x.ty);
                let e = mk(ExprKind::Unary(UnOp::Not, Box::new(x)), Types::INT, loc);
                if real {
                    self.folded(e)
                } else {
                    e
                }
            }
            UnaryOp::PreInc | UnaryOp::PreDec | UnaryOp::PostInc | UnaryOp::PostDec => {
                let mut x = self.expr(a);
                if let ExprKind::Cast(inner) = &x.kind {
                    if inner.is_lvalue() && self.types.unqual(inner.ty) == self.types.unqual(x.ty) {
                        self.warn(loc, "a cast is not an lvalue in C; ignored, as 816-tcc does");
                        x = (**inner).clone();
                    }
                }
                self.check_modifiable(&x, loc);
                let step = if let Some(p) = self.types.pointee(x.ty) {
                    if self.types.is_void(p) {
                        1
                    } else {
                        self.types.size(p)
                    }
                } else if self.types.is_arith(x.ty) {
                    1
                } else {
                    self.error(loc, format!("cannot increment value of type '{}'", self.types.display(x.ty)));
                    1
                };
                let inc = matches!(op, UnaryOp::PreInc | UnaryOp::PostInc);
                let prefix = matches!(op, UnaryOp::PreInc | UnaryOp::PreDec);
                let t = self.types.unqual(x.ty);
                mk(ExprKind::IncDec(Box::new(x), inc, prefix, step), t, loc)
            }
        }
    }

    pub(crate) fn check_modifiable(&mut self, x: &hir::Expr, loc: Loc) {
        if !x.is_lvalue() || matches!(x.kind, ExprKind::Str(_)) {
            self.error(loc, "expression is not assignable");
            return;
        }
        if self.types.is_const(x.ty) {
            self.error(loc, "cannot assign to a variable or member with const-qualified type");
        } else if self.types.is_array(x.ty) {
            self.error(loc, "array type is not assignable");
        } else if let Some(r) = self.types.record(x.ty) {
            if has_const_member(&self.types, r) {
                self.error(loc, "cannot assign to a struct with a const-qualified member");
            }
        }
    }

    fn binary(&mut self, op: BinaryOp, a: &ast::Expr, b: &ast::Expr, loc: Loc) -> hir::Expr {
        if matches!(op, BinaryOp::LogAnd | BinaryOp::LogOr) {
            let x = self.expr(a);
            let x = self.rvalue(x);
            let y = self.expr(b);
            let y = self.rvalue(y);
            if !self.types.is_scalar(x.ty) || !self.types.is_scalar(y.ty) {
                self.error(loc, "invalid operands to logical operator");
            }
            if let (Some(p), Some(q)) = (self.int_const(&x), self.int_const(&y)) {
                let r = if op == BinaryOp::LogAnd { p != 0 && q != 0 } else { p != 0 || q != 0 };
                return mk(ExprKind::IntConst(r as i64), Types::INT, loc);
            }
            let k = if op == BinaryOp::LogAnd { ExprKind::LogAnd(Box::new(x), Box::new(y)) } else { ExprKind::LogOr(Box::new(x), Box::new(y)) };
            return mk(k, Types::INT, loc);
        }
        let x = self.expr(a);
        let x = self.rvalue(x);
        let y = self.expr(b);
        let y = self.rvalue(y);
        self.binary_values(op, x, y, loc)
    }

    pub(crate) fn binary_values(&mut self, op: BinaryOp, x: hir::Expr, y: hir::Expr, loc: Loc) -> hir::Expr {
        let (xp, yp) = (self.types.is_ptr(x.ty), self.types.is_ptr(y.ty));
        match op {
            BinaryOp::Add if xp && self.types.is_integer(y.ty) => return self.ptr_add(x, y, false, loc),
            BinaryOp::Add if yp && self.types.is_integer(x.ty) => return self.ptr_add(y, x, false, loc),
            BinaryOp::Sub if xp && self.types.is_integer(y.ty) => return self.ptr_add(x, y, true, loc),
            BinaryOp::Sub if xp && yp => {
                let (pa, pb) = (self.types.pointee(x.ty).unwrap(), self.types.pointee(y.ty).unwrap());
                if !self.types.compatible_unqual(pa, pb) {
                    self.error(loc, "subtracting pointers to incompatible types");
                }
                let scale = if self.types.is_void(pa) { 1 } else { self.types.size(pa).max(1) };
                return mk(ExprKind::PtrDiff(Box::new(x), Box::new(y), scale), Types::INT, loc);
            }
            BinaryOp::Lt | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Ge | BinaryOp::Eq | BinaryOp::Ne => {
                let cop = match op {
                    BinaryOp::Lt => CmpOp::Lt,
                    BinaryOp::Gt => CmpOp::Gt,
                    BinaryOp::Le => CmpOp::Le,
                    BinaryOp::Ge => CmpOp::Ge,
                    BinaryOp::Eq => CmpOp::Eq,
                    _ => CmpOp::Ne,
                };
                if xp || yp {
                    let (x, y) = if xp && yp {
                        // 6.5.8p2, 6.5.9p2: pointers to compatible types, or
                        // (equality only) one side void * or a null constant.
                        let (pa, pb) = (self.types.pointee(x.ty).unwrap(), self.types.pointee(y.ty).unwrap());
                        let void_side = self.types.is_void(pa) || self.types.is_void(pb);
                        let equality = matches!(cop, CmpOp::Eq | CmpOp::Ne);
                        let null_side = self.is_null_constant(&x) || self.is_null_constant(&y);
                        if !self.types.compatible_unqual(pa, pb) && !(equality && (void_side || null_side)) {
                            let (a, b) = (self.types.display(x.ty), self.types.display(y.ty));
                            self.warn(loc, format!("comparison of distinct pointer types ('{}' and '{}')", a, b));
                        }
                        (x, y)
                    } else if xp {
                        if !self.is_null_constant(&y) && self.types.is_integer(y.ty) {
                            self.warn(loc, "comparison between pointer and integer");
                        }
                        let t = x.ty;
                        let y = self.convert(y, t);
                        (x, y)
                    } else {
                        if !self.is_null_constant(&x) && self.types.is_integer(x.ty) {
                            self.warn(loc, "comparison between pointer and integer");
                        }
                        let t = y.ty;
                        let x = self.convert(x, t);
                        (x, y)
                    };
                    return mk(ExprKind::Cmp(cop, Box::new(x), Box::new(y)), Types::INT, loc);
                }
                if !self.types.is_arith(x.ty) || !self.types.is_arith(y.ty) {
                    self.error(loc, "invalid operands to comparison");
                    return mk(ExprKind::IntConst(0), Types::INT, loc);
                }
                let (x, y, t) = self.arith_operands(x, y);
                if let (Some(p), Some(q)) = (self.int_const(&x), self.int_const(&y)) {
                    let signed = self.types.is_signed(t);
                    let (p, q) = if signed { (p as i128, q as i128) } else { (p as u64 as i128, q as u64 as i128) };
                    let r = match cop {
                        CmpOp::Eq => p == q,
                        CmpOp::Ne => p != q,
                        CmpOp::Lt => p < q,
                        CmpOp::Le => p <= q,
                        CmpOp::Gt => p > q,
                        CmpOp::Ge => p >= q,
                    };
                    return mk(ExprKind::IntConst(r as i64), Types::INT, loc);
                }
                if self.types.is_float(t) {
                    return self.folded(mk(ExprKind::Cmp(cop, Box::new(x), Box::new(y)), Types::INT, loc));
                }
                self.decided_by_type(cop, &x, &y, loc);
                return mk(ExprKind::Cmp(cop, Box::new(x), Box::new(y)), Types::INT, loc);
            }
            _ => {}
        }
        let bop = match op {
            BinaryOp::Add => BinOp::Add,
            BinaryOp::Sub => BinOp::Sub,
            BinaryOp::Mul => BinOp::Mul,
            BinaryOp::Div => BinOp::Div,
            BinaryOp::Rem => BinOp::Rem,
            BinaryOp::BitAnd => BinOp::And,
            BinaryOp::BitOr => BinOp::Or,
            BinaryOp::BitXor => BinOp::Xor,
            BinaryOp::Shl => BinOp::Shl,
            BinaryOp::Shr => BinOp::Shr,
            _ => unreachable!(),
        };
        let int_only = matches!(bop, BinOp::Rem | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr);
        let ok = if int_only { self.types.is_integer(x.ty) && self.types.is_integer(y.ty) } else { self.types.is_arith(x.ty) && self.types.is_arith(y.ty) };
        if !ok {
            self.error(loc, format!("invalid operands to binary expression ('{}' and '{}')", self.types.display(x.ty), self.types.display(y.ty)));
            return mk(ExprKind::IntConst(0), Types::INT, loc);
        }
        if matches!(bop, BinOp::Shl | BinOp::Shr) {
            let lt = self.promote(x.ty);
            let rt = self.promote(y.ty);
            let x = self.convert(x, lt);
            let y = self.convert(y, rt);
            if let (Some(p), Some(q)) = (self.int_const(&x), self.int_const(&y)) {
                if q >= 0 && q < self.types.bits(lt) as i64 {
                    let v = if bop == BinOp::Shl {
                        p.wrapping_shl(q as u32)
                    } else if self.types.is_signed(lt) {
                        p >> q
                    } else {
                        ((p as u64) & mask(self.types.bits(lt))).wrapping_shr(q as u32) as i64
                    };
                    return mk(ExprKind::IntConst(self.wrap_to(v, lt)), lt, loc);
                }
            }
            if let Some(q) = self.int_const(&y).filter(|q| *q < 0 || *q >= self.types.bits(lt) as i64) {
                self.warn(loc, format!("shift by {q} of a value with {} bits", self.types.bits(lt)));
            }
            return mk(ExprKind::Binary(bop, Box::new(x), Box::new(y)), lt, loc);
        }
        let (x, y, t) = self.arith_operands(x, y);
        if let (Some(p), Some(q)) = (self.int_const(&x), self.int_const(&y)) {
            let signed = self.types.is_signed(t);
            let bits = self.types.bits(t);
            let (up, uq) = ((p as u64) & mask(bits), (q as u64) & mask(bits));
            if signed {
                let exact = match bop {
                    BinOp::Add => Some(p as i128 + q as i128),
                    BinOp::Sub => Some(p as i128 - q as i128),
                    BinOp::Mul => Some(p as i128 * q as i128),
                    _ => None,
                };
                if let Some(e) = exact {
                    if e != self.wrap_to(e as i64, t) as i128 {
                        self.warn(loc, format!("overflow in expression; result is {} with type '{}'", self.wrap_to(e as i64, t), self.types.display(t)));
                    }
                }
            }
            let v = match bop {
                BinOp::Add => Some(p.wrapping_add(q)),
                BinOp::Sub => Some(p.wrapping_sub(q)),
                BinOp::Mul => Some(p.wrapping_mul(q)),
                BinOp::Div if q != 0 => Some(if signed { p.wrapping_div(q) } else { (up / uq) as i64 }),
                BinOp::Rem if q != 0 => Some(if signed { p.wrapping_rem(q) } else { (up % uq) as i64 }),
                BinOp::And => Some(p & q),
                BinOp::Or => Some(p | q),
                BinOp::Xor => Some(p ^ q),
                _ => None,
            };
            if let Some(v) = v {
                return mk(ExprKind::IntConst(self.wrap_to(v, t)), t, loc);
            }
        }
        mk(ExprKind::Binary(bop, Box::new(x), Box::new(y)), t, loc)
    }

    /// Between which values an integer expression lies, by its types and masks.
    fn between(&self, e: &hir::Expr) -> (i64, i64) {
        let of_type = |t: Ty| {
            let bits = self.types.bits(t).min(32);
            if matches!(self.types.kind(t), TyKind::Bool) {
                (0, 1)
            } else if self.types.is_signed(t) {
                (-1 << (bits - 1), (1 << (bits - 1)) - 1)
            } else {
                (0, (1 << bits) - 1)
            }
        };
        let own = of_type(e.ty);
        let inner = match &e.kind {
            ExprKind::IntConst(v) if self.types.is_signed(e.ty) => (*v, *v),
            ExprKind::IntConst(v) => ((*v as u64 & mask(self.types.bits(e.ty))) as i64, (*v as u64 & mask(self.types.bits(e.ty))) as i64),
            ExprKind::Cast(i) if self.types.is_integer(i.ty) => self.between(i),
            ExprKind::BitField(_, _, _, width, _, false) => (0, (1 << width) - 1),
            ExprKind::Binary(BinOp::And, a, b) => match (self.between(a), self.between(b)) {
                (_, (0.., m)) | ((0.., m), _) => (0, m),
                _ => own,
            },
            _ => own,
        };
        if inner.0 < own.0 || inner.1 > own.1 {
            own
        } else {
            inner
        }
    }

    /// Warns about a comparison with a constant that the other side's type
    /// decides: `k < 256` where `k` is a byte.
    fn decided_by_type(&mut self, op: CmpOp, x: &hir::Expr, y: &hir::Expr, loc: Loc) {
        let (cx, cy) = (self.int_const(x).is_some(), self.int_const(y).is_some());
        if cx == cy || !self.types.is_integer(x.ty) || self.types.bits(x.ty) > 32 {
            return;
        }
        let ((a, b), (c, d)) = (self.between(x), self.between(y));
        let (always, never) = match op {
            CmpOp::Lt => (b < c, a >= d),
            CmpOp::Le => (b <= c, a > d),
            CmpOp::Gt => (a > d, b <= c),
            CmpOp::Ge => (a >= d, b < c),
            CmpOp::Eq => (false, b < c || a > d),
            CmpOp::Ne => (b < c || a > d, false),
        };
        // `n >= 0 && n < SIZE` does no harm where n happens to be unsigned.
        let harmless = always && matches!((op, cy), (CmpOp::Ge, true) | (CmpOp::Le, false)) && (if cy { d } else { a }) == 0;
        if (always || never) && !harmless {
            let (low, high) = if cy { (a, b) } else { (c, d) };
            self.warn(loc, format!("comparison is always {always}: the other side is from {low} to {high}"));
        }
    }

    pub(crate) fn int_const(&self, e: &hir::Expr) -> Option<i64> {
        match e.kind {
            ExprKind::IntConst(v) => Some(v),
            _ => None,
        }
    }

    fn assign(&mut self, op: Option<BinaryOp>, a: &ast::Expr, b: &ast::Expr, loc: Loc) -> hir::Expr {
        let lhs = self.expr(a);
        self.check_modifiable(&lhs, loc);
        let rhs = self.expr(b);
        let rhs = self.rvalue(rhs);
        let lt = self.types.unqual(lhs.ty);
        match op {
            None => {
                let rhs = self.assign_convert(rhs, lt, loc, "assignment");
                // PVSnesLib's variable behind nmiSet.
                if matches!(&lhs.kind, ExprKind::Global(g) if self.globals[g.0 as usize].name == "nmi_handler") {
                    self.registers_interrupt_handler(&rhs, loc);
                }
                mk(ExprKind::Assign(Box::new(lhs), Box::new(rhs)), lt, loc)
            }
            Some(op) => {
                if self.types.is_ptr(lt) && matches!(op, BinaryOp::Add | BinaryOp::Sub) {
                    if !self.types.is_integer(rhs.ty) {
                        self.error(loc, "invalid operands to pointer compound assignment");
                    }
                    let pt = self.types.pointee(lt).unwrap();
                    let scale = if self.types.is_void(pt) { 1 } else { self.types.size(pt) };
                    let it = self.promote(rhs.ty);
                    let rhs = self.convert(rhs, it);
                    return mk(ExprKind::PtrCompoundAssign(Box::new(lhs), Box::new(rhs), scale, op == BinaryOp::Sub), lt, loc);
                }
                let bop = match op {
                    BinaryOp::Add => BinOp::Add,
                    BinaryOp::Sub => BinOp::Sub,
                    BinaryOp::Mul => BinOp::Mul,
                    BinaryOp::Div => BinOp::Div,
                    BinaryOp::Rem => BinOp::Rem,
                    BinaryOp::BitAnd => BinOp::And,
                    BinaryOp::BitOr => BinOp::Or,
                    BinaryOp::BitXor => BinOp::Xor,
                    BinaryOp::Shl => BinOp::Shl,
                    BinaryOp::Shr => BinOp::Shr,
                    _ => unreachable!(),
                };
                let int_only = matches!(bop, BinOp::Rem | BinOp::And | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr);
                let ok =
                    if int_only { self.types.is_integer(lt) && self.types.is_integer(rhs.ty) } else { self.types.is_arith(lt) && self.types.is_arith(rhs.ty) };
                if !ok {
                    self.error(loc, "invalid operands to compound assignment");
                    return lhs;
                }
                // The operation type: shifts use the promoted left type.
                let op_ty = if matches!(bop, BinOp::Shl | BinOp::Shr) { self.promote(lt) } else { self.usual(lt, rhs.ty) };
                let rhs = if matches!(bop, BinOp::Shl | BinOp::Shr) {
                    let rt = self.promote(rhs.ty);
                    self.convert(rhs, rt)
                } else {
                    self.convert(rhs, op_ty)
                };
                mk(ExprKind::CompoundAssign(bop, Box::new(lhs), Box::new(rhs), op_ty), lt, loc)
            }
        }
    }

    fn conditional(&mut self, c: &ast::Expr, a: &ast::Expr, b: &ast::Expr, loc: Loc) -> hir::Expr {
        let c = self.expr(c);
        let c = self.rvalue(c);
        if !self.types.is_scalar(c.ty) {
            self.error(loc, "used type where a scalar is required");
        }
        let x = self.expr(a);
        let x = self.rvalue_or_void(x);
        let y = self.expr(b);
        let y = self.rvalue_or_void(y);
        let (xt, yt) = (self.types.unqual(x.ty), self.types.unqual(y.ty));
        let (x, y, t) = if self.types.is_arith(xt) && self.types.is_arith(yt) {
            let t = self.usual(xt, yt);
            let x = self.convert(x, t);
            let y = self.convert(y, t);
            (x, y, t)
        } else if self.types.is_void(xt) || self.types.is_void(yt) {
            (x, y, Types::VOID)
        } else if self.types.is_ptr(xt) && self.types.is_ptr(yt) {
            // Pointer to void wins; otherwise combine qualifiers.
            let (px, py) = (self.types.pointee(xt).unwrap(), self.types.pointee(yt).unwrap());
            let q = self.types.quals(px) | self.types.quals(py);
            let base = if self.types.is_void(px) || self.types.is_void(py) { Types::VOID } else { self.types.unqual(px) };
            let tq = self.types.with_quals(base, q);
            let t = self.types.ptr(tq);
            let x = self.convert(x, t);
            let y = self.convert(y, t);
            (x, y, t)
        } else if self.types.is_ptr(xt) && self.is_null_constant(&y) {
            let y = self.convert(y, xt);
            (x, y, xt)
        } else if self.types.is_ptr(yt) && self.is_null_constant(&x) {
            let x = self.convert(x, yt);
            (x, y, yt)
        } else if self.types.is_record(xt) && self.types.compatible(xt, yt) {
            (x, y, xt)
        } else {
            if self.types.is_ptr(xt) || self.types.is_ptr(yt) {
                self.warn(loc, "pointer/integer type mismatch in conditional expression");
                let t = if self.types.is_ptr(xt) { xt } else { yt };
                let x = self.convert(x, t);
                let y = self.convert(y, t);
                return mk(ExprKind::Cond(Box::new(c), Box::new(x), Box::new(y)), t, loc);
            }
            self.error(loc, "incompatible operand types in conditional expression");
            (x, y, xt)
        };
        if let Some(cv) = self.int_const(&c) {
            if let (Some(_), Some(_)) = (self.int_const(&x), self.int_const(&y)) {
                return if cv != 0 { x } else { y };
            }
        }
        mk(ExprKind::Cond(Box::new(c), Box::new(x), Box::new(y)), t, loc)
    }

    fn call(&mut self, f: &ast::Expr, args: &[ast::Expr], loc: Loc) -> hir::Expr {
        // Implicit declaration of an unknown function (C89): warn, declare
        // `int f()`.
        let callee = match &f.kind {
            ast::ExprKind::Ident(n) if self.lookup(n).is_none() && !n.starts_with("__builtin_") => {
                self.warn(loc, format!("implicit declaration of function '{}'", n));
                let ft = self.types.func(FuncSig { ret: Types::INT, params: vec![], variadic: false, proto: false });
                let gid = self.declare_global(n, ft, hir::Linkage::External, true, loc);
                self.scopes[0].insert(n.clone(), Sym::Global(gid));
                mk(ExprKind::Global(gid), ft, f.loc)
            }
            _ => self.expr(f),
        };
        // Builtins.
        if let ExprKind::Global(g) = &callee.kind {
            let name = self.globals[g.0 as usize].name.clone();
            match name.as_str() {
                "__builtin_va_start" | "__builtin_va_end" | "__builtin_va_copy" => {
                    // `va_start`'s second argument, the last named parameter,
                    // says nothing new (C23 drops it).
                    let macro_name = &name["__builtin_".len()..];
                    let mut list = args.iter().take(if macro_name == "va_copy" { 2 } else { 1 }).map(|a| self.expr(a)).collect::<Vec<_>>().into_iter();
                    let (ap, from) = (list.next(), list.next());
                    let ap = ap.filter(|a| self.is_va_list(a));
                    let Some(ap) = ap else {
                        self.error(loc, format!("first argument to '{macro_name}' is not a va_list"));
                        return mk(ExprKind::IntConst(0), Types::VOID, loc);
                    };
                    let kind = match macro_name {
                        "va_copy" => {
                            let Some(from) = from else {
                                self.error(loc, "too few arguments to 'va_copy'");
                                return mk(ExprKind::IntConst(0), Types::VOID, loc);
                            };
                            let from = self.rvalue(from);
                            let from = self.assign_convert(from, ap.ty, loc, "va_copy");
                            let copy = mk(ExprKind::Assign(Box::new(ap.clone()), Box::new(from)), ap.ty, loc);
                            ExprKind::Cast(Box::new(copy))
                        }
                        "va_start" => {
                            if !self.func.as_ref().is_some_and(|f| f.variadic) {
                                self.error(loc, "'va_start' used in a function with fixed arguments");
                            }
                            ExprKind::VaStart(Box::new(ap))
                        }
                        _ => ExprKind::IntConst(0),
                    };
                    return mk(kind, Types::VOID, loc);
                }
                "__builtin_expect" => {
                    if let Some(a) = args.first() {
                        let x = self.expr(a);
                        return self.rvalue(x);
                    }
                }
                "__builtin_unreachable" | "__builtin_trap" => {
                    return mk(ExprKind::IntConst(0), Types::VOID, loc);
                }
                "__builtin_constant_p" => {
                    let v = args.first().map(|a| {
                        let x = self.expr(a);
                        self.eval_int(&x).is_some()
                    });
                    return mk(ExprKind::IntConst(v.unwrap_or(false) as i64), Types::INT, loc);
                }
                _ => {}
            }
        }
        let is_designator = matches!(callee.kind, ExprKind::Global(_)) && self.types.is_func(callee.ty);
        let fptr = if is_designator {
            callee
        } else {
            let c = self.rvalue(callee);
            if let Some(p) = self.types.pointee(c.ty) {
                if self.types.is_func(p) {
                    c
                } else {
                    self.error(loc, "called object is not a function or function pointer");
                    return mk(ExprKind::IntConst(0), Types::INT, loc);
                }
            } else if self.types.is_func(c.ty) {
                c
            } else {
                self.error(loc, format!("called object type '{}' is not a function or function pointer", self.types.display(c.ty)));
                return mk(ExprKind::IntConst(0), Types::INT, loc);
            }
        };
        let fty = if self.types.is_func(fptr.ty) { fptr.ty } else { self.types.pointee(fptr.ty).unwrap() };
        let sig = self.types.sig(fty).unwrap().clone();
        let mut out = Vec::new();
        if self.types.is_record(sig.ret) && !self.types.is_complete(sig.ret) {
            self.error(loc, format!("this function returns the incomplete type '{}'", self.types.display(sig.ret)));
        }
        if sig.proto && (args.len() < sig.params.len() || (!sig.variadic && args.len() > sig.params.len())) {
            self.error(
                loc,
                format!(
                    "too {} arguments to function call, expected {}, have {}",
                    if args.len() < sig.params.len() { "few" } else { "many" },
                    sig.params.len(),
                    args.len()
                ),
            );
        }
        for (i, a) in args.iter().enumerate() {
            let x = self.expr(a);
            let x = self.rvalue(x);
            let x = if sig.proto && i < sig.params.len() {
                let pt = sig.params[i];
                self.assign_convert(x, pt, a.loc, "argument")
            } else {
                // Default argument promotions.
                if matches!(self.types.kind(x.ty), TyKind::Float(FloatKind::Float)) {
                    self.convert(x, Types::DOUBLE)
                } else if self.types.is_integer(x.ty) {
                    let t = self.promote(x.ty);
                    self.convert(x, t)
                } else {
                    x
                }
            };
            out.push(x);
        }
        // SNES: a function passed to nmiSet, or to <snesio.h>'s snes_on_line,
        // runs in interrupt context.
        if let ExprKind::Global(g) = &fptr.kind {
            let handler = match &*self.globals[g.0 as usize].name {
                "nmiSet" => out.first(),
                "snes_on_line" => out.get(1),
                _ => None,
            };
            if let Some(a) = handler {
                self.registers_interrupt_handler(a, loc);
            }
        }
        mk(ExprKind::Call(Box::new(fptr), out), sig.ret, loc)
    }

    /// The functions `e` may name run in interrupt context.
    fn registers_interrupt_handler(&mut self, e: &hir::Expr, loc: Loc) {
        match &e.kind {
            ExprKind::AddrOf(inner) | ExprKind::Cast(inner) | ExprKind::Comma(_, inner) => self.registers_interrupt_handler(inner, loc),
            ExprKind::Cond(_, a, b) => {
                self.registers_interrupt_handler(a, loc);
                self.registers_interrupt_handler(b, loc);
            }
            ExprKind::Global(g) if self.globals[g.0 as usize].is_func => {
                self.interrupt_roots.insert(self.globals[g.0 as usize].name.clone());
            }
            ExprKind::IntConst(_) => {}
            _ if self.interrupt_pragma => {}
            _ => self.diags.push(loomcc_pp::Diag::warning(
                loc,
                "cannot tell which function becomes the interrupt handler: name each one with '#pragma loomcc interrupt(function)'",
            )),
        }
    }
}

fn has_const_member(types: &Types, r: &Record) -> bool {
    r.fields.iter().any(|f| types.is_const(f.ty) || types.record(f.ty).is_some_and(|r2| has_const_member(types, r2)))
}

pub(crate) fn mask(bits: u32) -> u64 {
    if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

fn parse_hex_float(s: &str) -> Option<f64> {
    let s = &s[2..];
    let (mant, exp) = match s.find(['p', 'P']) {
        Some(i) => (&s[..i], s[i + 1..].parse::<i32>().ok()?),
        None => (s, 0),
    };
    let (int, frac) = match mant.find('.') {
        Some(i) => (&mant[..i], &mant[i + 1..]),
        None => (mant, ""),
    };
    let mut v = 0f64;
    for c in int.chars() {
        v = v * 16.0 + c.to_digit(16)? as f64;
    }
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        v += c.to_digit(16)? as f64 * scale;
        scale /= 16.0;
    }
    Some(v * 2f64.powi(exp))
}
