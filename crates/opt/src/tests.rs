//! Every program runs in the interpreter before and after optimisation and
//! must print the same output and exit status.

use loomcc_ir::interp::Machine;
use loomcc_pp::{Level, Options, Preprocessor};
use std::path::Path;

fn compile(src: &str) -> loomcc_ir::Module {
    let mut pp = Preprocessor::new(Options { target_macros: true, ..Default::default() });
    let toks = pp.run_source(Path::new("t.c"), "t.c", src.to_string());
    let (tu, pd) = loomcc_parse::parse(&toks);
    let (unit, sd) = loomcc_sema::check(&tu, "t.c", loomcc_sema::types::Layout::snes());
    let errs: Vec<String> = pp.diags.iter().chain(&pd).chain(&sd).filter(|d| d.level == Level::Error).map(|d| pp.sources.render(d)).collect();
    assert!(errs.is_empty(), "{:?}", errs);
    let (m, ld) = loomcc_ir::lower::lower_units(&[unit]);
    assert!(ld.is_empty());
    m
}

fn run(m: &loomcc_ir::Module) -> (Result<i64, String>, String) {
    let mut mc = Machine::new(m);
    let r = mc.run_main("main");
    (r.exit, r.out)
}

pub const PROGRAMS: &[&str] = &[
    r#"static const short data[] = { 1, 2, 5, 9 };
    static int increasing(const short *x, int n) { int i, seen = 0; short prev;
      for (i = 0; i < n; i++) { short cur = x[i]; if (seen && cur <= prev) return 0; prev = cur; seen = 1; } return 1; }
    int main(void) { return increasing(data, 4) * 4 + increasing(data, 2) * 2 + increasing(data, 0); }"#,
    r#"int printf(const char *, ...);
    int main(void) { int a = 30000, b = 30000; unsigned u = 65535u; unsigned char c = 250; signed char s = -3;
      printf("%d %u %d %d %d\n", a + b, u + 1u, c + 10, s >> 1, (int)(unsigned char)(c + 10)); return (a + b) < 0; }"#,
    r#"int printf(const char *, ...);
    typedef struct { unsigned char kind; unsigned char *data; int x, y; } Obj;
    Obj objs[3]; unsigned char buf[8] = { 1, 2, 3, 4, 5, 6, 7, 8 };
    int sum(const Obj *o, int n) { int t = 0; int i; for (i = 0; i < n; i++) t += o[i].x * o[i].y + o[i].data[i]; return t; }
    int main(void) { int i; for (i = 0; i < 3; i++) { objs[i].kind = i; objs[i].data = buf + i; objs[i].x = i + 1; objs[i].y = 10 * i; }
      printf("%d\n", sum(objs, 3)); return objs[2].data[1]; }"#,
    r#"int printf(const char *, ...);
    int classify(int x) { switch (x) { case 0: return 10; case 1: case 2: return 20; case 5: x += 100; case 6: return x; default: return -1; } }
    int main(void) { int i, acc = 0, n = 0; for (i = 0; i < 8; i++) acc += classify(i);
      do { n++; if (n == 3) continue; if (n > 5) break; } while (1); printf("%d %d\n", acc, n); return 0; }"#,
    r#"int printf(const char *, ...);
    unsigned short tri(unsigned short rows, unsigned short cols) { unsigned short r, c, acc = 0;
      for (r = 0; r < rows; r++) for (c = r; c < cols; c++) acc = (unsigned short)(acc + (r ^ c) + 1u); return acc; }
    int grid[4][5];
    int main(void) { int y, x, s = 0; for (y = 0; y < 4; y++) for (x = 0; x < 5; x++) grid[y][x] = y * 7 + x * 3;
      for (y = 3; y >= 0; y--) for (x = 0; x < 5; x++) s += grid[y][x] * (x - y);
      printf("%u %d\n", tri(9, 12), s); return 0; }"#,
    r#"int printf(const char *, ...);
    int fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
    int twice(int (*f)(int), int x) { return f(f(x)); }
    int inc(int x) { return x + 1; }
    static int sq(int x) { return x * x; }
    int main(void) { int a[10], i, *p = a, *q = &a[9]; for (i = 0; i < 10; i++) a[i] = i;
      printf("%d %d %d %d %d\n", fib(12), twice(inc, 5), sq(7), *(q - 2), (int)(q - p)); return 0; }"#,
    r#"int printf(const char *, ...);
    unsigned fact(unsigned n, unsigned acc) { if (n <= 1) return acc; return fact(n - 1, acc * n); }
    int gcd(int a, int b) { if (b == 0) return a; return gcd(b, a % b); }
    int swapper(int a, int b, int n) { if (n == 0) return a * 10 + b; return swapper(b, a, n - 1); }
    void count(int *out, int n) { if (n == 0) return; *out += n; count(out, n - 1); }
    int main(void) { int c = 0; count(&c, 10);
      printf("%u %d %d %d %d\n", fact(7, 1), gcd(1071, 462), swapper(1, 2, 3), swapper(1, 2, 4), c); return 0; }"#,
    r#"int printf(const char *, ...);
    unsigned char kind[8] = { 1, 0, 2, 3, 0, 1, 4, 2 };
    short px[8] = { 10, -20, 30, -40, 50, -60, 70, -80 };
    long big[8] = { 100000, 2, 3, -4, 5, 6, 7, 8 };
    signed char sv[8] = { -3, 5, -128, 127, 0, -1, 1, 2 };
    unsigned char order[8] = { 7, 3, 0, 5, 1, 6, 2, 4 };
    int step(unsigned char n) { unsigned char i, c = 0; long t = 0; short s = 0;
      for (i = 0; i < n; i++) { unsigned char slot = order[i];
        if (kind[slot] == 2) s += px[slot]; else if (kind[slot] > 2) s -= px[slot];
        t += big[slot] + px[slot]; if (sv[slot] < -1) c++; if (sv[slot] >= 2) c += 2; if (slot >= 4) c += 3; }
      return (int)(t & 0x7fff) + s + c; }
    int main(void) { printf("%d %d %d\n", step(8), step(5), step(0)); return 0; }"#,
    r#"int printf(const char *, ...);
    unsigned char a[10] = { 3, 1, 4, 1, 5, 9, 2, 6, 5, 3 };
    int post(unsigned char n) { unsigned char i = 0; int s = 0; while (i++ < n) s += i; return s; }
    int prev(unsigned char n) { unsigned char p, have = 0, k; int s = 0, s2 = 0;
      for (k = 0; k < n; k++) { if (have) s += p * 3 + p; p = a[k]; s2 += p + (p << 1); have = 1; }
      return s * 100 + s2; }
    int chase(unsigned char i, unsigned char lim) { unsigned char old; int c = 0;
      do { old = i; i = a[i]; if (old < i) c += 1; if (old == lim) break; c += 10; } while (c < 200);
      return c; }
    int main(void) { printf("%d %d %d %d %d\n", post(5), prev(10), prev(3), chase(0, 9), chase(2, 1)); return 0; }"#,
];

#[test]
fn optimisation_preserves_behaviour() {
    for src in PROGRAMS {
        let m = compile(src);
        let before = run(&m);
        assert!(before.0.is_ok(), "{:?}", before);
        for level in [1u8, 2] {
            let mut o = m.clone();
            crate::optimize_module(&mut o, &crate::Options { level, inline: true, ..Default::default() });
            loomcc_ir::verify::verify_module(&o).unwrap();
            let after = run(&o);
            assert_eq!(before, after, "level {} changed behaviour of:\n{}\n{}", level, src, loomcc_ir::print_module(&o));
        }
    }
}

#[test]
fn copies_are_retargeted() {
    let m = compile("unsigned short f(unsigned short n) { unsigned short i, s = 0; for (i = 0; i < n; i++) s += i; return s; }");
    let mut o = m.clone();
    crate::optimize_module(&mut o, &Default::default());
    let text = loomcc_ir::print_module(&o);
    let movs = text.lines().filter(|l| l.contains(" = i16 %")).count();
    assert_eq!(movs, 0, "{}", text);
}

#[test]
fn tail_recursion_becomes_a_loop() {
    let m = compile("int gcd(int a, int b) { if (b == 0) return a; return gcd(b, a % b); }");
    let mut o = m.clone();
    crate::optimize_module(&mut o, &Default::default());
    let text = loomcc_ir::print_module(&o);
    assert!(!text.contains("call"), "{}", text);
}

#[test]
fn widening_is_deterministic() {
    // Several bytes whose shared widenings land at the start of one block:
    // the order of those copies must not depend on hash order.
    let src = "unsigned char a[8], b[8], c[8]; int g;
      int f(unsigned char i, unsigned char j, unsigned char k, int t) {
        unsigned char x = a[i], y = b[j], z = c[k];
        if (t) { g = x + y + z; return a[x] + b[y] + c[z] + x * 2 + y * 3 + z * 4; }
        return 0; }";
    let m = compile(src);
    let mut first = None;
    for _ in 0..16 {
        let mut o = m.clone();
        crate::optimize_module(&mut o, &Default::default());
        let text = loomcc_ir::print_module(&o);
        match &first {
            None => first = Some(text),
            Some(t) => assert_eq!(t, &text),
        }
    }
}

#[test]
fn a_long_chain_of_small_functions_does_not_multiply() {
    let mut src = String::from("extern volatile int v; int f0(int a) { return a + v; }\n");
    for k in 1..60 {
        src += &format!("int f{k}(int a) {{ return f{}(a * v) + {k}; }}\n", k - 1);
    }
    src += "int main(void) { return f59(1); }";
    let mut m = compile(&src);
    let size = |m: &loomcc_ir::Module| m.funcs.iter().flat_map(|f| &f.blocks).map(|b| b.insts.len()).sum::<usize>();
    let before = size(&m);
    crate::optimize_module(&mut m, &Default::default());
    assert!(size(&m) < before * 6, "{} -> {}", before, size(&m));
}

/// The masks and widenings left in the loops of `f` once optimised.
fn masks(body: &str) -> usize {
    let mut m = compile(&format!("unsigned char a[256], b[256]; unsigned short w[256]; void f(unsigned char n) {{ unsigned char i; {body} }}"));
    crate::optimize_module(&mut m, &Default::default());
    loomcc_ir::verify::verify_module(&m).unwrap();
    let f = &m.funcs[0];
    let loops = crate::licm::find_loops(f);
    let mask = |i: &&loomcc_ir::Inst| {
        use loomcc_ir::*;
        matches!(i, Inst::Conv { kind: ConvKind::Zext, .. } | Inst::Bin { op: BinOp::And, b: Operand::Imm(0xff), .. })
    };
    (0..f.blocks.len()).filter(|b| loops.iter().any(|l| l.body.contains(b))).map(|b| f.blocks[b].insts.iter().filter(mask).count()).sum()
}

#[test]
fn byte_counters_that_cannot_wrap_need_no_masks() {
    assert_eq!(masks("for (i = 0; i < 64; i++) a[i] = b[i];"), 0);
    assert_eq!(masks("for (i = 0; i < 255; i++) { a[i] = b[i]; b[i] = i; }"), 0);
    assert_eq!(masks("for (i = 200; i != 0; i--) a[i] = b[i];"), 0);
    assert_eq!(masks("for (i = 250; i >= 5; i -= 5) a[i] = b[i];"), 0);
    assert_eq!(masks("for (i = 0; i != 100; i++) { if (a[i] == n) break; a[i] = 0; }"), 0);
}

#[test]
fn byte_counters_that_may_wrap_are_masked_once() {
    assert_eq!(masks("for (i = 0; i <= n; i++) { a[i] = b[i]; w[i] = 1; }"), 1);
    assert_eq!(masks("i = 0; do { a[i] = b[i]; w[i] = 1; } while (++i);"), 1);
    assert_eq!(masks("for (i = 0; i < 252; i += 5) { a[i] = b[i]; w[i] = 1; }"), 1);
}

#[test]
fn what_one_side_of_a_test_wants_is_done_there() {
    // The start of a printf: a letter needs no defaults.
    let mut m = compile(
        "void put(int); int more(int, int); void text(const char *f) { char c; while ((c = *f++) != 0) { int width = 7;
         if (c != '%') { put(c); continue; } while ((c = *f++) == '0') width += 3; more(width, c); } }",
    );
    crate::optimize_module(&mut m, &crate::Options { level: 2, ..Default::default() });
    crate::late::finish(&mut m, false, true);
    let f = &m.funcs[0];
    let first = |b: &loomcc_ir::Block| b.insts.iter().any(|i| matches!(i, loomcc_ir::Inst::Mov { src: loomcc_ir::Operand::Imm(7), .. }));
    let place: Vec<_> = f.blocks.iter().filter(|b| first(b)).collect();
    assert_eq!(place.len(), 1);
    assert_eq!(place[0].term.succs().len(), 1, "{}", loomcc_ir::print_func(f));
}
