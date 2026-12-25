//! Checks on the emitted assembly for bugs that produced wrong code. They
//! need no assembler or emulator; the programs that show each bug when run
//! are in tests/tests (F40 to F44 in tests/docs/FINDINGS.md).

use loomcc_pp::{Level, Options, Preprocessor};
use std::path::Path;

/// Compiles the units as one program, without the optimiser.
fn asm(units: &[&str]) -> String {
    asm_with(units, crate::Callbacks::Unknown)
}

fn asm_with(units: &[&str], callbacks: crate::Callbacks) -> String {
    let mut hirs = Vec::new();
    for (i, src) in units.iter().enumerate() {
        let name = format!("t{}.c", i);
        let mut pp = Preprocessor::new(Options { target_macros: true, ..Default::default() });
        let toks = pp.run_source(Path::new(&name), &name, src.to_string());
        let (tu, pd) = loomcc_parse::parse(&toks);
        let (unit, sd) = loomcc_sema::check(&tu, &name, loomcc_sema::types::Layout::snes());
        let errs: Vec<String> = pp.diags.iter().chain(&pd).chain(&sd).filter(|d| d.level == Level::Error).map(|d| pp.sources.render(d)).collect();
        assert!(errs.is_empty(), "{:?}", errs);
        hirs.push(unit);
    }
    let (m, d) = loomcc_ir::lower::lower_units(&hirs);
    assert!(d.is_empty());
    let o = crate::compile_module(&m, &crate::Options { tag: "t".into(), callbacks, ..Default::default() });
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    o.asm
}

/// The instructions of a function's body, trimmed.
fn body<'a>(asm: &'a str, func: &str) -> Vec<&'a str> {
    let label = format!("lcb_{}:", func);
    let v: Vec<&str> = asm.lines().skip_while(|l| *l != label).skip(1).take_while(|l| *l != ".ENDS").map(str::trim).collect();
    assert!(!v.is_empty(), "no body for {} in:\n{}", func, asm);
    v
}

fn count(lines: &[&str], what: &str) -> usize {
    lines.iter().filter(|l| **l == what).count()
}

/// Calls of `func`, at the end of a function as a jump.
fn calls(lines: &[&str], func: &str) -> usize {
    count(lines, &format!("jsl {func}")) + count(lines, &format!("jml {func}"))
}

#[test]
fn a_reload_whose_flags_are_tested_stays() {
    let a = asm(&["unsigned g; int f(unsigned n) { g = 1u << n; if (g) return 7; return 9; }"]);
    let b = body(&a, "f");
    let k = b.iter().position(|l| *l == "sta.w g").unwrap();
    assert_eq!(b[k + 1], "lda.w g", "{}", a);
}

#[test]
fn volatile_reads_after_writes_stay() {
    let a = asm(&["volatile unsigned v; unsigned f(unsigned a) { v = a; return v; } unsigned g(unsigned a) { volatile unsigned l; l = a; return l; }"]);
    assert_eq!(count(&body(&a, "f"), "lda.w v"), 1, "{}", a);
    let g = body(&a, "g");
    let frame = |op: &str| g.iter().filter(|l| l.starts_with(op) && l.contains("lcc_cstack")).count();
    assert_eq!((frame("sta.w"), frame("lda.w")), (1, 1), "{}", a);
}

#[test]
fn a_redundant_reload_still_goes() {
    let a = asm(&["unsigned g, h; void f(unsigned a) { g = a; h = g + 1; }"]);
    assert_eq!(count(&body(&a, "f"), "lda.w g"), 0, "{}", a);
}

#[test]
fn result_words_are_not_live_across_the_call() {
    for (ty, words) in [("unsigned", &["$00"][..]), ("long", &["$00", "$04"]), ("char *", &["$00", "$02"])] {
        let a = asm(&[&format!(
            "unsigned x, n; {ty} f(void) {{ x = 1; return 0; }}
             void g(unsigned a, unsigned b, unsigned c) {{ for (; a; a--) {{ f(); n += a; n += b; n += c; }} }}"
        )]);
        let g = body(&a, "g");
        let k = g.iter().position(|l| *l == "jsl lcb_f").unwrap();
        for w in words {
            assert!(!g[k..].iter().any(|l| l.ends_with(&format!(".b {}", w))), "{} in use across a call returning {}:\n{}", w, ty, a);
        }
    }
}

const HELPER: &str = "unsigned out; void helper(unsigned *p) { unsigned t[4], i; for (i = 0; i < 4; i++) t[i] = p[i]; for (i = 0; i < 4; i++) out += t[i]; }";

#[test]
fn interrupt_code_calls_its_own_copy_through_a_pointer() {
    let a = asm(&[&format!(
        "{HELPER} void nmiSet(void (*)(void)); unsigned d[4]; void (*hook)(unsigned *) = helper;
         void on_nmi(void) {{ hook(d); }} int main(void) {{ nmiSet(on_nmi); for (;;) hook(d); }}"
    )]);
    assert_eq!(calls(&body(&a, "on_nmi"), "lcb_helper__nmi"), 1, "{}", a);
    assert_eq!(calls(&body(&a, "main"), "lcb_helper__nmi"), 0, "{}", a);
}

#[test]
fn a_handler_defined_in_another_unit_is_an_interrupt_root() {
    let handler = format!("{HELPER} unsigned d[4]; void on_nmi(void) {{ helper(d); }}");
    let main = "void nmiSet(void (*)(void)); void on_nmi(void); void helper(unsigned *); unsigned e[4];
                int main(void) { nmiSet(on_nmi); for (;;) helper(e); }";
    for units in [[main, &handler[..]], [&handler[..], main]] {
        let a = asm(&units);
        assert_eq!(calls(&body(&a, "on_nmi"), "lcb_helper__nmi"), 1, "{}", a);
        assert_eq!(calls(&body(&a, "main"), "lcb_helper"), 1, "{}", a);
    }
}

#[test]
fn main_line_code_calls_its_own_copy_of_a_handler() {
    let a = asm(&[&format!(
        "{HELPER} void nmiSet(void (*)(void)); unsigned d[4]; void on_nmi(void) {{ helper(d); }}
         int main(void) {{ on_nmi(); nmiSet(on_nmi); for (;;) ; }}"
    )]);
    assert_eq!(calls(&body(&a, "main"), "lcb_on_nmi__main"), 1, "{}", a);
    assert_eq!(calls(&body(&a, "on_nmi__main"), "lcb_helper"), 1, "{}", a);
}

#[test]
fn frames_stay_apart_through_a_pointer_to_another_unit() {
    let a = asm(&[
        "void helper(unsigned *); void (*fp)(unsigned *) = helper; unsigned d[4]; unsigned r;
         int main(void) { unsigned t[4], i; for (i = 0; i < 4; i++) t[i] = i; fp(d); for (i = 0; i < 4; i++) r += t[i]; return 0; }",
        HELPER,
    ]);
    // Where each function's 8-byte array starts in the static frames.
    let array = |f: &str| -> i32 {
        let l = *body(&a, f).iter().find(|l| l.starts_with("sta.w lcc_cstack_t") && l.ends_with(",x")).unwrap();
        l.trim_start_matches("sta.w lcc_cstack_t").trim_start_matches('+').trim_end_matches(",x").parse().unwrap_or(0)
    };
    assert!((array("main") - array("helper")).abs() >= 8, "overlapping arrays:\n{}", a);
}

#[test]
fn the_entry_function_clears_bss() {
    let a = asm(&["char c; unsigned g; unsigned other(void) { return g; } int main(void) { return other(); }"]);
    let main: Vec<&str> = a.lines().skip_while(|l| *l != "main:").map(str::trim).take(8).collect();
    assert_eq!(main, ["main:", "ldx.w #$0", "lcc_clear_t:", "stz.w c,x", "inx", "inx", "cpx.w #$4", "bcc lcc_clear_t"], "{}", a);
    // One byte and one word: a pad byte rounds the section up.
    assert!(a.contains("lcc_bsspad_t dsb 1"), "{}", a);
    // A call from within the program must not clear again.
    let k = a.find("lcb_main:").unwrap();
    assert!(a[..k].contains("lcc_clear_t:") && !a[k..].contains("lcc_clear_t"), "{}", a);
}

#[test]
fn constants_are_split_over_sections() {
    let a = asm(&["const char a[20000] = {1}, b[20000] = {2}, c = 3, d = 4; int f(int i) { return a[i] + b[i] + c + d; }"]);
    assert_eq!(a.matches(".SECTION \"lcc.rodata").count(), 3, "{}", a);
}

#[test]
fn arguments_pvsneslib_reads_too_high_are_there() {
    let pushes = |call: &str| {
        let a = asm(&[&format!(
            "typedef unsigned char u8; typedef unsigned u16;
             void setModeHdmaGradient(u8); void oamMetaDraw8(u16, int, int, u8 *, u16); void consoleSetTextPal(u8, u8 *, u8); void consoleSetvwTextMapAttr(u8);
             void other(u8); u8 *p; void f(void) {{ {call}; }}"
        )]);
        // (In bytes.)
        let (mut bytes, mut wide) = (0, true);
        for l in body(&a, "f").iter().take_while(|l| !l.starts_with("jsl")) {
            match l.split(['.', ' ']).next().unwrap() {
                "sep" => wide = false,
                "rep" => wide = true,
                "pha" => bytes += 1 + wide as u32,
                "pea" | "pei" => bytes += 2,
                _ => {}
            }
        }
        bytes
    };
    assert_eq!(pushes("other(3)"), 1);
    assert_eq!(pushes("setModeHdmaGradient(3)"), 2);
    assert_eq!(pushes("consoleSetvwTextMapAttr(3)"), 2);
    assert_eq!(pushes("consoleSetTextPal(1, p, 3)"), 7);
    assert_eq!(pushes("oamMetaDraw8(1, 2, 3, p, 4)"), 14);
}

#[test]
fn the_entry_assembly_calls_knows_an_interrupt() {
    let names = |v: &[&str]| crate::Callbacks::Assembly(v.iter().map(|n| n.to_string()).collect());
    let src = "void nmiSet(void (*)(void)); void hook(void); void library(void); unsigned n; void back(void) { n++; } void other(void) { n--; }
               void on_nmi(void) { hook(); } int main(void) { back(); other(); nmiSet(on_nmi); for (;;) ; }";
    let a = asm_with(&[src], names(&["hook", "back"]));
    assert!(a.contains("back:\n  tdc\n  beq lcb_back_main\n  jml.l back__nmi\n"), "{}", a);
    assert!(!a.contains("other__nmi"), "{}", a);
    // Nothing the interrupt calls can come back: no copies.
    let a = asm_with(&[&src.replace("hook(); }", "library(); }")], names(&["hook", "back"]));
    assert!(!a.contains("back__nmi"), "{}", a);
}

#[test]
fn a_last_call_is_a_jump() {
    let a = asm(&["void g(void); void h(unsigned); void f(void) { g(); g(); } void k(void) { h(1); }"]);
    assert_eq!(body(&a, "f")[1..], ["jsl g", "jml g"], "{}", a);
    // The argument has to be taken off the stack first.
    assert_eq!(count(&body(&a, "k"), "jsl h"), 1, "{}", a);
}

#[test]
fn a_pointer_in_x_steps_there() {
    let a = asm(&["extern char a[9]; void clear(void) { char *p = a; do { *p = 0; p += 2; } while (p != a + 8); }"]);
    assert_eq!(count(&body(&a, "clear"), "txa"), 0, "{}", a);
}
