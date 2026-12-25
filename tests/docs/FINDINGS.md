# Findings: loomcc behaviour the suite believes is wrong

Each entry: the test(s), the expected result (with the rule behind it), and
what loomcc did, with the loomcc commit it was seen at. Entries move to
"Fixed" with the commit that fixed them; tests are never edited to match
loomcc. The runner prints the build time of the loomcc binary it ran.

Latest full run: loomcc 481d369 (build of 2026-09-26 12:41 UTC; 810f627 and 69b0b91 change only docs): 2845 results (the tiers plus the wrapped c-testsuite and gcc.dg/cpp), 2813 PASS, 22 FAIL, 10 XFAIL. The 22 are F3, F4, F23 (with the gcc.dg/cpp tests that echo it) and F27; nothing new in T1-T3. Two new code generation findings, F29 and F30, came from rerunning the wrapped tcc tests2 (`130_large_argument.c`, which passed on the build of 08:16 UTC). F20 still reproduces; F24 is fixed.

## Open

### F3. Pure hide sets over-paint in deferred expansion (since 2ee694c)

Tests: `t1-pp/rescan/defer-recursion.c`, `t1-pp/rescan/eval-repeat.c`.

```c
#define EMPTY()
#define DEFER(id) id EMPTY()
#define EXPAND(...) __VA_ARGS__
#define A() 1 DEFER(B)()
#define B() 2 DEFER(A)()
EXPAND(EXPAND(A()))
```

Expected `1 2 1 B ()`; loomcc prints `1 2 A ()`. C17 6.10.3.4p2 paints a
name only when it is met while *that* macro's replacement is being
rescanned. A's replacement is finished when B's expansion produces the
second A, so that A stays available; gcc, clang and MSVC's conforming
preprocessor agree. In Prosser's algorithm the hide set of B's invocation is
`HS(B) ∩ HS(")") ∪ {B}`, and both `B` and its `)` came from A's
replacement, so A is in it and the new A is painted. The EVAL/DEFER
recursion idiom (Boost.PP, P99, Cloak) depends on the standard behaviour.
Loom's C does not use it: low priority.

### F4. `__VA_OPT__` details (since 2ee694c; the diagnostics were fixed in 1fc1258)

- `t1-pp/variadic/va-opt-c23-examples.c`, `va-opt-empty-expansion.c`: `F(EMP)`
  with `#define EMP` must give `f(0)` (C23 6.10.5.1 EXAMPLE: `__VA_OPT__`
  tests whether the variable arguments *expand* to nothing); loomcc gives
  `f(0,)`.
- `va-opt-paste.c`: `#define H4(X, ...) __VA_OPT__(a X ## X) ## b` with
  `H4(, 1)` must give `a b` (the `__VA_OPT__` result ends in a placemarker,
  and that is what `## b` pastes with); loomcc gives `ab`.
- `va-opt-stringize.c`: `#__VA_OPT__(...)` must stringize the replacement
  (`H3(, 0)` gives `""`); loomcc leaves `#` in the output.

Fixed (F3 and F4): the expander tracks which macros are being rescanned, as C
words it, instead of hide sets; `__VA_OPT__` is replaced as a parameter
is. `tests/t7-random/pp.py` compares random macros with gcc and clang.

### F33. Constraint diagnostics missing, from gcc.dg (481d369)

`external/wrap-gcc-dg-errors.py` wraps 186 of GCC's gcc.dg compile tests
that expect errors (each dg-error becomes `loomcc-diagnostic` at its line;
clang must agree, and must accept the rest of the file under
-pedantic-errors -Werror=vla). loomcc passes 101. Besides F31 and F32, 82
fail because loomcc accepts a line silently. Grouped (first missing line
per test; the list is in the run output):

| group | tests (gcc.dg) | rule |
|---|---|---|
| redeclarations | `decl-2`, `decl-3` (enumerator), `decl-4` (parameter), `redecl-2` (block scope), `redecl-12`, `redecl-13`, `redecl-18`, `redecl-22`, `pr117757-1`, `pr123716`, `pr15360-1`, `noreturn-6` | 6.7p3, 6.2.7 |
| incomplete and invalid types | `array-7`, `pr123461-1`, `pr65050` (array of incomplete element), `pr63549`, `pr69483` (object of incomplete type), `pr27953`, `c99-array-nonobj-1`, `c99-flex-array-*` (6 tests: no named members, in a union, nested, initialised), `struct-empty-3`, `pr67432` (`enum {}`), `c99-tag-4`, `pr14475` (forward enum), `incomplete-typedef-1`, `pr108043` (compound literal of function type), `pr105149`, `pr100532-1` | 6.7.2.1, 6.7.2.2, 6.7.2.3, 6.7.6.2, 6.5.2.5 |
| constant expressions | `case-const-3`, `enum-const-3`, `enum3`, `bitfld-14`, `c99-const-expr-5/6/10`, `c11-static-assert-3`, `c99-init-3`, `c99-intconst-2` (`#if` constant too large) | 6.6, 6.8.4.2, 6.7.2.2 |
| declarations and specifiers | `anon-struct-9`, `anon-struct-15` (duplicate members through anonymous structs), `c11-anon-struct-3`, `declspec-8`, `funcdef-storage-1`, `register-var-3`, `c11-noreturn-5`, `c99-restrict-1/3`, `c99-arraydecl-1/3`, `c99-bool-2`, `c99-impl-int-1`, `c11-parm-omit-1`, `c11-stdarg-1`, `va-arg-4` (`f(...)`), `nested-func-3`, `pr113262` | 6.7, 6.7.3, 6.7.4, 6.9.1 |
| expressions and conversions | `Wincompatible-pointer-types-5`, `diag-aka-4`, `c99-func-4` (`char *p = __func__`), `lvalue-7`, `pointer-arith-4/8` (void arithmetic and `sizeof(void)`), `bitfld-12` (`offsetof` a bit-field), `c99-array-lval-5`, `c11-generic-2` (two defaults), `pr45750`, `Wreturn-mismatch-3`, `pr29521-2` (`return` with a void expression) | 6.5, 6.5.16.1, 6.8.6.4 |
| other | `c11-uni-string-2` (`L"a" u8"b"`), `c11-static-assert-8` (C23 form), `c11-binary-constants-2`, `c99-init-2` (GNU range designator), `extra-semi-3`, `large-size-array`, `large-size-array-3`, `vla-18`, `pr30551-3` (`void main(char)`) | various; the last group is partly quality, not constraint |

Some of these overlap F27. None changes code generation for valid code;
they matter for users who expect loomcc to catch their mistakes the way gcc
and clang do. The tests are run with
`./run-tests external/fetched/gcc-dg-errors-wrapped` (after
`external/fetch.sh gcc-dg && external/wrap-gcc-dg-errors.py`).

Mostly fixed (4924e76): of 200 mistakes written from the rules of C17, each
compared with clang, 40 passed silently and 7 do now. Those are the C23 forms
`f(...)` and a parameter without a name in a definition, `return g();` of a
void `g`, a stray `;`, `_Thread_local` (there is one thread), `_Alignas` below
the type's own alignment (it has no effect) and arrays of structs with a
flexible member. The new messages do not appear in any of PVSnesLib's
examples or in Loom. Tests: `t3-sema/constraint/redeclared*.c`,
`incomplete-types*.c`, `initializer-shapes.c`. The gcc.dg count above was not
taken again.

### F20. Source files must be UTF-8 (65be77e, still in 1fc1258)

GCC torture `execute/20000227-1.c` has a raw 0xFF byte inside a string
literal. loomcc stops with `stream did not contain valid UTF-8`. The source
character set is implementation-defined, but 816-tcc and clang accept such
bytes in literals (passing them through unchanged), and Latin-1 bytes in
SNES text strings are plausible. Low priority.

Fixed: a byte that is not UTF-8 is kept as it is. Test: `t4-exec/string/latin1.c`
(which also holds wide strings: `L"\x1234"` lost its high byte).

### F36. Defining a variadic function was not supported (fixed)

`va_start`/`va_arg`/`va_end` report "variadic functions are not supported by
the 65816 backend". Calling variadic functions compiled by 816-tcc (printf)
works. Loom's C defines none.

Fixed: a function with `...` is always called through its 816-tcc entry, with
the arguments on the stack, and gets a hidden parameter that points at the
first variable one. `va_arg` reads the stack in place. Tests:
`t4-exec/variadic/`, `t5-snes/interop/variadic-both-ways.c`,
`t5-snes/nmi/variadic-shared.c`.

### F39. Initialised data over one bank cannot link (limit; reported since)

Csmith seed 5002 has 61,463 bytes of initialised globals. PVSnesLib's
start-up code copies initial values from the `glob.data` section, which
wlalink must place in a single ROM bank ("No room for section
"glob.data" (61463 bytes) in ROM bank 0"). A fix needs loomcc's own copy
of the initial values in bank-sized pieces, and a start-up hook to copy
them. Loom's samples have under 2 KB.

Now an error that says so and suggests `const`: a game cannot use that much
initialised RAM. Test: `t5-snes/unsupported/data-over-a-bank.c`.

## Design questions

### Q2. PVSnesLib's `int32_t` under loomcc

devkitsnes's `stddef.h` (and `stdint.h`) choose `typedef long long int
int32_t;` when `__65816__` is defined; `long long` was 64 bits in loomcc
then. It has had 32 since F50, so either header gives the same type.
loomcc now ships its own headers (1fc1258; `t3-sema/headers/stdint-widths.c`
passes), but Loom's build puts devkitsnes/include on the `-I` path.
Answered in 481d369: loomcc's headers win under Loom's include order;
`t6-loom/run/q2-int32-widths.c` checks it with the T6 drivers' options.

### Q3. Pointers that step across the $7E/$7F WRAM boundary

`t5-snes/data/wram-bank-crossing.c` (XFAIL). WRAM is one 128 KiB block, so
a pointer walking up from `$7E:FFF8` could continue into `$7F:0000`. loomcc
(since bfdacc7, "no bank copy on pointer steps") increments only the low 16
bits, so `p` after 16 steps is `$7E:0008`; 816-tcc keeps the pointer right
but its stores through `*p++` wrap within bank `$7E`. Neither can happen for
an object the toolchain lays out (no section spans a bank), so this matters
only for code that addresses WRAM absolutely, as some engines do for big
buffers. Worth a sentence in loomcc's documentation either way.

## Fixed

- **F24 the interpreter lacked libc functions** (`strcpy` in c-testsuite
  `00180.c` and tcc tests2 `29_array_address.c` under `--run-ir`): fixed in
  481d369; both pass.
- **F1 `#line` ignored**: fixed in 1fc1258 (all `t1-pp/line/*` pass).
- **F2 `_Pragma` not implemented**: fixed in 1fc1258.
- **F4, the diagnostic half** (`__VA_OPT__` nested, without `(`, unbalanced,
  outside a variadic macro): fixed in 1fc1258.
- **F5 missing diagnostics for directive constraint violations**: fixed in 1fc1258.
- **F6 `__has_include` gaps**: fixed in 1fc1258.
- **F7 `#define` with no name reported at `<built-in>:0`**: fixed in 1fc1258.
- **F8 lexical errors not diagnosed**: fixed in 1fc1258.
- **F9 a parameter named like a typedef**: fixed in 65be77e.
- **F10 declaration-specifier constraints** (`int char`, `void v;`,
  duplicate members, flexible member not last, 17-bit bit-field, `&register`,
  `int a[0]`, `void *` arithmetic, constant overflow, `= {}`, label at end of
  block, K&R implicit int): fixed in 1fc1258.
- **F11 bit-field layout with mixed unit types**: fixed in 65be77e.
- **F12 negative pointer offsets**: fixed in 65be77e.
- **F13 struct arguments not copied**: fixed in 65be77e.
- **F14 statics with the same name in two units**: fixed in 65be77e.
- **F16 struct by value across the 816-tcc ABI**: fixed in 65be77e.
- **F17 mcpp suite: preprocessor panic on an unterminated call in
  `#include`, and the missing diagnostics**: fixed in 1fc1258, except
  e_ucn (now F23). (mcpp's e_18_4 line 30, `THIS$AND$THAT`, is no longer
  expected to be an error: `$` is an identifier character for loomcc.)
- **F18 the offsetof idiom not folded (Loom's actor.c did not compile)**:
  fixed in 1fc1258; all 31 T6 units compile and assemble.
- **F19 a loop-carried variable assigned late**: fixed in 1fc1258 (or 9fd0628).
- **F15 32-bit multiply/divide/shift and recursion in `rom`**: implemented in
  cac2523; every T4 test passes in `rom` (the remaining UNRESOLVED results
  were emulator starvation, now retried).
- **F21 member of a struct rvalue**: fixed in 83ca7a1.
- **F22 stack overflow on many case labels**: fixed by 83ca7a1 (driver on a
  deep-recursion-safe thread).
- **Q1 32-bit member alignment**: loomcc now aligns 32-bit members to 4
  like 816-tcc (1fc1258); `t3-sema/layout/thirty-two-bit-member.c` passes.

### F25. Re-entrant calls through 816-tcc code corrupt unit locals (rom; build of 2026-09-26 ~08:00)

Test: `t5-snes/interop/reentrant-chain.c`. `unit_step` (loomcc) calls
`tcc_step` (816-tcc) which calls `unit_step` again, three levels deep; each
activation keeps a local (`mine`) live across the call. Expected 213 (host,
host16 and the 816-tcc-only ROM agree); loomcc's ROM fails the CHECK. This is
the case loomcc PLAN section 8 names: a call into foreign code can re-enter
the unit, so a function reachable that way cannot keep its locals in one
static frame (or must save it around external calls).

Fixed in loomcc 179dd28; the tests pass.

### F26. 32-bit results from 816-tcc functions lose their high word (cac2523, rom)

Tests: `t5-snes/interop/i32-across-abi.c` (line 12),
`t5-snes/interop/shared-struct-array.c` (line 17). Calling an 816-tcc
function that returns a 32-bit integer (its `long long`, loomcc's `long`):
`tcc_i32_add(100000, -30000)` comes back as 4464 (70000 & 0xffff),
`tcc_u32_mix(7, 0x12345678, -1)` as 0x567e. The 816-tcc ABI returns the
high word in `tcc__r0h` (DP $02); loomcc reads only `tcc__r0`. (Passing
32-bit arguments to 816-tcc and returning 32-bit results to it both work:
`tcc_calls_scale(-70000)` gives the right value.)

Fixed in loomcc 179dd28; the tests pass.

### F29. Stack-relative offsets past 255 wrap (rom; release build of 08:16 UTC and 481d369)

Test: `t4-exec/call/struct-arg-300-bytes.c` (CHECK at line 15; ir, host,
host16 and 816-tcc's ROM pass). A 300-byte struct passed by value: the
callee copies its parameter from the stack with `lda n,s`, and the 65816's
stack-relative mode takes an 8-bit offset. loomcc emits the offset modulo
256 (`lda 254,s` is followed by `lda 0,s`, `lda 2,s` ... for bytes 256 and
up of the argument area), so everything past the first 252 bytes of
arguments is read from the wrong place. Silent wrong code. It needs a
different addressing path once the offset passes 255 (`tsc`, add, and a
direct-page or long-indirect copy, or a block move). Loom passes nothing
this large, so it is low risk for Loom, but any function with more than
about 250 bytes of parameters is affected.

Fixed in loomcc e247f27: the prologue reads arguments through a long
pointer once the argument area passes 255 bytes, and a whole-struct push
to an 816-tcc callee copies through `[$1c],y`. The tests pass.

### F30. The frame save around foreign calls copies the whole unit, one word at a time (rom; 481d369)

Tests: `t5-snes/interop/big-frame-foreign-call.c` (does not link:
`No room for section "lcc.loomcc_test_main" (48120 bytes)`), and tcc tests2
`130_large_argument.c` (wrapped external suite; it passed on the build of
08:16 UTC). The F25 fix saves the unit's static frame area on the hardware
stack around every call into foreign code (here printf, compiled by
816-tcc). The save is the entire unit's `lcc.cstack` area (every function's
frame, 10,778 bytes in 130_large_argument), not the caller's live slots, and
it is unrolled: `lda.w`/`pha` per word before the call and `pla`/`sta.w`
per word after it, about 8 bytes of code per word per call site. One
function with a 6,000-byte local array makes `main`, which has almost no
locals of its own, 48 KB of code for two printf calls. The same save puts
that many bytes on the SNES hardware stack in bank 0, which a stack in low
RAM cannot hold for frames of this size. Suggestions: save only the frames
of functions that can be re-entered (the ones reachable from the callee's
callbacks) and only their live slots; save with a loop or `mvn` block move
to a separate save stack rather than the hardware stack. Loom's Cliffside
build works (its frames are small), so this is a scaling problem; it
turns into a link failure or a stack overflow as units grow.

Fixed in loomcc e247f27: only the caller's own frame words live across
the call are saved (every active member of a recursive component saves
its own frame), with pushes for 16 bytes or less and an `mvn` block move
beyond; a save over 1024 bytes is an error diagnostic, not silent stack
use; libc functions are known not to call back. The tests pass (and
`130_large_argument.c` again).

### F34. A struct-returning call loses a scalar argument staged in $00 (rom; b63113c)

Found by `tests/t7-random/run.py --shapes --small --no-foreign` (seed 7:
no big frames, no foreign calls, so neither F29 nor F30) and still failing
after their fix. C-Reduce took it to 579 bytes with an out-of-bounds store it
introduced; the hand-cleaned form is
`tests/t4-exec/call/struct-return-with-scalar-argument.c`. The IR interpreter
passes; the ROM fails.

For `f = h(f, a)`, where `E h(E i, u16 k)` returns a struct, the caller
emits

```
  lda.w a          ; k staged in $00
  sta.b $00
  ...              ; struct argument copied into h's frame
  lda.w #lcc_cstack_u0
  sta.b $1c        ; hidden result pointer
  ...
  lda.b $1c
  sta.b $00        ; result pointer into $00/$02: overwrites k
  lda.b $1e
  sta.b $02
  lda.b $00
  sta.b $04        ; "k" into its argument slot: now the frame address
  jsl lcb_h
```

The argument moves into $00-$04 are a parallel copy done in sequence
without checking that a source is also a destination. With `g.d != 0` in
place of `g.d || 0` in h, h's frame layout changes, k is no longer staged
in $00, and the program passes, so the failure depends on where the
register allocator puts the staged value. The fix belongs where the call's
argument moves are ordered: sequence the moves (or go through a temporary)
so that none overwrites a source still to be read.

Fixed in loomcc aeeb0c2: the hidden result pointer is formed in scratch
and stored after the parallel argument move; index-register arguments
whose direct-page source the move overwrites are parked on the stack; an
816-tcc result homed on its own high word ($02 or $04) is stored high word
first. The test passes.

### F23. Preprocessor diagnostics still missing (1fc1258)

| test | rule | loomcc |
|---|---|---|
| `t1-pp/variadic/too-few-variadic-args.c` (`M(x)` for `M(X, ...)`) | C17 6.10.3p4 (constraint; C23 relaxes it) | silent |
| `t1-pp/predef/undef-predefined.c` (`#undef __FILE__`) | 6.10.8p2 (undefined; gcc and clang warn) | silent for `__FILE__` (`__STDC__` is diagnosed) |
| `t1-pp/mcpp/e_ucn.c` line 6 (`#define macro\U0000001F`) | 6.4.3p2: a UCN may not name a control character | silent |

The wrapped GCC `gcc.dg/cpp` tests also flag `defined` produced by macro
expansion (`defined.c`) and a directive inside macro arguments
(`mac-dir-2.c`); both are undefined behaviour that gcc diagnoses, so they are
quality issues only.

Fixed in loomcc 0da033c: all three are diagnosed (a missing variadic
argument only when the macro body does not use `__VA_OPT__` or
`, ## __VA_ARGS__`, which are written for the empty case).

### F27. Constraint violations found by the new T2/T3 tests (cac2523)

| test | rule | loomcc |
|---|---|---|
| `t2-parse/errors/array-of-void.c` (`void a[3];`) | 6.7.6.2p1 | accepted |
| `t2-parse/errors/auto-at-file-scope.c`, `register-at-file-scope.c` | 6.9p2 | accepted |
| `t2-parse/errors/empty-struct.c` (`struct Empty { };`) | 6.7.2.1p8 (syntax: a member is required) | accepted |
| `t2-parse/errors/enum-member-repeated.c` (`enum E { A, B, A };`) | 6.7.1 (redeclaration) | accepted |
| `t2-parse/errors/restrict-on-non-pointer.c` (`restrict int x;`) | 6.7.3p2 | accepted |
| `t3-sema/constraint/redeclare-different-linkage.c` (`int x; static int x;`) | 6.2.2p7 (undefined; clang errors) | silent |
| `t3-sema/constraint/sizeof-void.c` | 6.5.3.4p1 | silent |
| `t3-sema/expr/pointer-compare-mismatch.c` (`int *` == `char *`) | 6.5.9p2 | silent |

Fixed in loomcc 0da033c: errors for the array of void, auto/register at
file scope, the repeated enumerator, restrict on a non-pointer and the
linkage conflict; warnings for the empty struct, `sizeof(void)` and the
distinct pointer comparison. The tests pass.

### F31. A panic on an enumerator of LLONG_MAX (481d369; high priority, a crash)

Tests: `t3-sema/constraint/enum-value-too-large.c`,
`enum-value-too-large-then-next.c` (and gcc.dg `c11-enum-1.c`).
`enum big { BIG = 9223372036854775807LL };` makes loomcc panic at
`crates/sema/src/check.rs:414:17: attempt to add with overflow`, even with
no enumerator after it. Expected: a diagnostic (6.7.2.2p2: the value must be
representable as an int; loomcc already warns for values that are merely
too big for 16 bits).

Fixed in loomcc 0da033c: an implicit enumerator after the largest value is
an overflow error, not an arithmetic panic. The tests pass.

### F32. Two scope rules give spurious errors (481d369)

- `t3-sema/scope/tag-in-parameter-list.c` (from gcc.dg `struct-in-proto-1.c`):
  `int f(struct S { int i; } s) { return sizeof(struct S); }`: a tag
  declared in a function definition's parameter list is in scope, and
  complete, in the body (6.2.1p4). loomcc: `invalid application of 'sizeof'
  to an incomplete type 'struct S'`.
- `t3-sema/scope/inner-extern-composite-type.c` (from gcc.dg `redecl-14.c`):
  an inner-block `extern IA5 *a[];` completes the element type for that
  scope (6.2.7p4 composite type); loomcc keeps the file-scope `IA *` and
  rejects `sizeof(*a[0])`. 816-tcc does the same. Esoteric.

Also seen: after a real error (`void foo(); int foo[] = {0};`, gcc.dg
`pr69819.c`) loomcc adds a spurious second error on the earlier line
(`variable has incomplete type 'void ()'`). Cosmetic.

Fixed in loomcc 0da033c (both scope rules; composite types now recurse
through pointers and array elements). The cosmetic second error after
`pr69819.c`'s real one remains.

### F35. Compiler crashes found by sweeping 14,304 C files (0da033c)

`loomcc -fsyntax-only` and `-S` over every C file in this suite and the
fetched GCC testsuites (gcc.dg, gcc.c-torture) found 63 crashes and 8
timeouts, all in inputs outside Loom's subset:

| class | example | fix |
|---|---|---|
| stack overflow (21 files): `va_arg` of a struct type recursed between the aggregate and lvalue lowerings | `931004-2.c` | an error (variadic functions are unsupported, F36) |
| shift-count underflow (16): a `long long` bit-field wider than 32 bits | `bitfld-3.c`, `920501-3.c` | an error |
| `#line 18446744073709551616` overflowed the next line number | `cpp/line6.c` | clamped (the warning stays) |
| initialising a flexible array member wrote past the object | `pr56078.c` | an error (a GNU extension) |
| a 6x10^17-byte array aborted in allocation | `pr65680.c` | an error: no object may exceed the 16 MiB address space |
| a switch case range of 2^64 overflowed | `pr34154.c` | 128-bit arithmetic |
| `-fsyntax-only` quadratic in file-scope declarations (over 60 s) | `limits-externdecl.c` | globals indexed by name (2.5 s) |

Tests: `t3-sema/robust/*.c`, `t5-snes/unsupported/*.c`.

Fixed in loomcc d1ab81f.

### F37. Compile time on huge functions (mostly fixed; low priority)

The debug build takes 90 s at `-S` for `gcc.c-torture/compile/20001226-1.c`
and over 120 s for `limits-caselabels.c` (10,000 case labels): the backend's
per-instruction liveness queries are quadratic in function size. Loom's
largest functions compile in well under a second.

Fixed in loomcc 503c160: branch relaxation relaxed one branch per pass
over the whole function (quadratic); it now relaxes every out-of-range
branch in each pass, reaching the same fixed point (the M9 ROMs are
byte-identical). Release build: `20001226-1.c` 83 s to 7.9 s,
`limits-caselabels.c` over 120 s to 9.9 s, `pr43058.c` 12.5 s. An array
sized by its initializer is now bounded by the 16 MiB address space too
(`large-size-array-2.c` laid out an 8 GiB object). Still slow:
`limits-fndefn.c`, a function with 100,000 parameters (over 10 minutes).

Later (788d4f0): the search for registers to keep in X and Y computed the
liveness of all registers for each one. A function of 2,500 statements and
`if`s now takes 1.7 s instead of 37 s, with the same output. Thousands of
variables or parameters in use at the same time are still slow (3,000: 9 s);
their code does not fit a ROM bank.

### F38. Branching on a shift by a variable count tested the loop counter (rom; 4903574)

Found by Csmith seed 4103 (`tests/t7-random/run.py --csmith --seeds 4001-4200`),
reduced with C-Reduce (30 minutes, to 1.7 KB) and then by hand. Test:
`t4-exec/expr/branch-on-variable-shift.c`. A shift by a variable count is a
loop (`asl a; dey; bne`); code generation claimed afterwards that N and Z
reflected the result, but the last instruction to set them was `dey`, so
`if (1 << n)` branched on the zero count and was taken as false. The flags
are now trusted only when the last emitted instruction sets them from A.

Fixed in loomcc 0a86f99.

### F28. A function bigger than a ROM bank could not link (cac2523, rom; fixed)

Csmith seed 239 (`tests/t7-random/run.py --csmith --seeds 239`): loomcc
compiles `func_1` to 34,570 bytes, and wlalink reports `No room for section
"lcc.lcsu0_0_func_1" (34570 bytes) in ROM bank 0`. A 32 KiB LoROM bank is
the hard limit for one SUPERFREE section; loomcc could split huge functions,
limit inlining into them, or at least say which function is too big.
816-tcc cannot assemble this program either (its stack offsets overflow).

Fixed in loomcc c333847. When a function's code overflows a bank, the
driver compiles again without inlining into it. If it is still too big,
the backend splits it at block boundaries into bank-sized sections:
- a branch to another section becomes `jml`, and a conditional one skips
  over it on the inverted condition;
- falling into the next section is an explicit `jml`;
- a jump-table entry for another section goes through a `jml` trampoline
  in the table's section;
- a cross-section target gets a global alias, since WLA-DX labels starting
  with `_` are local to their section.

A warning names the function and its size. Seeds 239, 4097, 4182, 5197,
5409, 5413 and 5443, which could not link, now run on the ROM and agree
with host16. Test: `t5-snes/codegen/function-larger-than-a-bank.c` (69.5 KB,
three sections).

### F40. A reload after a store was removed although its flags or its value mattered (fc8cb18, rom)

Test: `t4-exec/expr/branch-on-stored-shift.c`. In `g = 1u << n; if (g)` the
shift loop ends in `dey`, `g` is stored, and code generation reloads it to
set the flags (F38's fix). The peephole pass then removed `lda.w g` after
`sta.w g` as redundant, and the branch tested the counter's flags: always
zero. The same rule removed the read in `v = a; return v;` for a volatile
`v`. Of 1,828 generated programs of the form "compute, store, test", 78 gave
a wrong result, from this and F41.

Fixed in loomcc dcb6439: the load goes only when it is not volatile and the flags
are set again before a label, branch or call. The volatile half is checked in
`crates/w65816/src/tests.rs`.

### F41. A value kept in $00 across a call that writes its result there (fc8cb18, rom)

Test: `t4-exec/call/return-word-live-across-call.c`. A function with an
816-tcc entry stores its result in `tcc__r0` ($00; also $02 for a pointer's
bank, $04 for a 32-bit high word) even when called internally. That store was
not among the direct-page words its callers were told it changes. It showed
only when the function used no other word: a caller's loop counter in $00 was
reset by every call and the loop never ended.

Fixed in loomcc dcb6439.

### F42. Interrupt code shared frames with main-line code through a function pointer (fc8cb18, rom)

Test: `t5-snes/nmi/pointer-shared-helper.c`. The interrupt copies (`__nmi`)
were made only for functions reached by direct calls. A helper reached
through a pointer from both contexts had one static frame. With an interrupt
injected after each instruction in turn, 182 of 215 positions gave a wrong
result.

Fixed in loomcc dcb6439: in interrupt code a call through a pointer compares it
with each address-taken function of matching parameters and calls that
function's copy; other pointers (foreign code) are called as before. Main-line
code that calls a handler directly now also gets its own copy. Still open: F45.

### F43. A function's address taken in one unit was not known where it is defined (fc8cb18, rom)

Test: `t4-exec/call/pointer-to-other-unit.c`. The call graph did not see that
a call through a pointer reaches such a function, so its static frame could
overlap its caller's. Hidden when the caller also calls code outside the
program, which is assumed to reach every function.

Fixed in loomcc dcb6439.

### F44. A handler passed to nmiSet in one unit and defined in another was not an interrupt root (fc8cb18, rom)

Test: `t5-snes/nmi/handler-in-other-unit.c`. As F43, for interrupts: no
copies were made at all, and every helper shared with main-line code had one
frame (308 of 358 interrupt positions gave a wrong result). The usual layout
of a game with more than one file. Loom registers and defines its handler in
the same unit.

Fixed in loomcc dcb6439.

### F45. Assembly called from an interrupt that calls back into C (1c79962, rom)

Test: `t5-snes/nmi/callback-from-assembly.c`, with an NMI at each instruction
in turn (`loomcc-nmi: everywhere`). Interrupt code gets its own copies of the
C functions it reaches (F42), but hand-written assembly calls a C function by
its one public name: when an interrupt handler called assembly that calls back
into C, and main-line code used that C function too, both ran the same copy
with the same static frame.

A function that assembly names (`--asm`, `--asm-callbacks`), and that an
interrupt can reach through external code, now has a copy with an entry of its
own. The public entry goes on to it when the direct page is not 0: PVSnesLib
runs the handler with another direct page, and it is 0 at every other call.
Without either option loomcc knows nothing about the assembly and does as
before.

### F46. Zero-initialised variables were not zero at power-on (1c79962, rom with garbage in RAM)

Tests: `crates/w65816/src/tests.rs`, and every ROM test, since the built-in
emulator starts with WRAM full of $55. A console powers on with garbage in
RAM. PVSnesLib's crt0 clears `SECTIONEND_.bss - SECTIONSTART_.bss` bytes, but
every object brings its own `.bss` section and the difference is the size of
one of them: the variables of the others keep their garbage (816-tcc's too).

Fixed for loomcc's own variables: `main`'s 816-tcc entry (or that of
`--entry=NAME`) clears them before anything else. Those of 816-tcc objects
and hand assembly still depend on crt0.

### F47. `char s[] = "text"` did not store the terminating zero (1c79962, ir and rom)

Test: `t4-exec/array/char-array-reinit.c`. For an automatic array the zero
bytes of the string were left out, on the assumption that the array had been
cleared; it had not when the string is the whole initialiser. `char s[12] =
"text"` left the whole tail unset. Hidden by RAM that is zero at power-on, but
not when a declaration is reached twice.

### F48. A program with more than one bank of constants did not link (1c79962, rom)

Test: `t5-snes/data/rom-tables-many-banks.c` compiled as one program. All
constants went into one section, and wlalink places a section whole in one
bank. They now go into sections of about 2 KB; a single object larger than a
bank is an error with its name.

### F49. Two switches with one default gave a label twice (1c79962)

Test: `t4-exec/stmt/two-switches-one-default.c`. The label after a jump
table's range check was named after the default block, so two dense switches
in one function that leave to the same block did not assemble. Found by
building PVSnesLib's `audio/musicHiROM`. It is now a fresh label.

### F50. `long long` was 64 bits, PVSnesLib's `u32` is one (1c79962)

Test: `t5-snes/interop/long-long-is-u32.c`. 816-tcc's `long long` has four
bytes and 32-bit arithmetic, and `<snes.h>` defines `u32` as `unsigned long
long`. loomcc refused arithmetic on it and laid out a structure holding one
differently. `long long` now has 32 bits for the SNES; `--long-long=64`
brings back C's for `-fsyntax-only` and `--run-ir`, and the suite uses it
there.

### F51. The target of a structure assignment was evaluated twice (1c79962, ir and rom)

Test: `t4-exec/struct/assignment-as-value-once.c`. When the value of the
assignment was used, as in `f(*p++ = s)` or `a = b[i++] = s`, the left side
was evaluated once for the copy and again for the value: `p` moved twice.

### F52. Inline assembly outside functions was dropped (1c79962)

Test: `t5-snes/unsupported/inline-asm.c`. `asm("...");` at file scope and
`int f(void) asm("name")` were accepted and ignored. Both are errors now, as
inside functions; 816-tcc has no inline assembly either. (Later loomcc learned it:
`t5-snes/asm/inline.c`.)

### F53. A handler stored in nmi_handler was not known to be one (1c79962, rom)

Test: `t5-snes/nmi/handler-variable.c`. Only a function named in the
argument of `nmiSet()` became an interrupt root. PVSnesLib documents
`nmi_handler = f;` too, and `nmiSet(c ? f : g)` is possible: the handler then
shared static frames with the code it interrupts. All are seen now, and a
handler that cannot be told (`nmiSet(p)`) gives a warning that asks for
`#pragma loomcc interrupt(f)`.

### F54. Large programs took minutes to compile (1c79962)

Test: `a_long_chain_of_small_functions_does_not_multiply` in `crates/opt`.
Three causes, found with generated programs:

- small functions were inlined through whole call chains into every function
  of the chain: 300 of them gave 15 MB of assembly in 26 seconds. Nested
  inlining now stops four levels deep or after 200 instructions;
- the values live across a call that may re-enter its function were worked
  out again, for the whole function, at each call;
- merging blocks started over after each merge.

600 functions with three calls each: over a minute before, 1.3 s now. No
benchmark changed in size or speed.

### F55. PVSnesLib functions that read past their arguments (601fcfb, rom)

Tests: `t5-snes/interop/reads-past-arguments.c`, `crates/w65816/src/tests.rs`; found with the example
`graphics/Effects/HDMAGradient`. Not loomcc's fault, but visible when a
project changes compilers. In 4.6.0 and 4.8.0:

| function | reads |
|---|---|
| `setModeHdmaGradient` | its argument at `8,s`; it is at `7,s` |
| `oamMetaDraw8` | `ofsgfx` at `22,s`; it is at `20,s` |
| `consoleSetTextPal` | the byte `palsize` as 16 bits |
| `consoleSetvwTextMapAttr` | the byte `mapAttr` as 16 bits |

They get what the caller has on the stack there, with 816-tcc often a local
variable that makes it look right. loomcc puts the argument there again, or a
zero byte (`pad_arguments`), so that they do what their documentation says.

### F56. A note about X outlived X (6a3ca40, rom)

Test: `t4-exec/loops/index-in-x.c`; found by the byte-loop generator
(`t7-random/run.py --loops`). The code generator notes which value X and Y
hold. Putting a register in its home in X, or a doubled index in X, left the
older note standing, and a later use of the older value read X. No program in
the tests, the examples or Loom was wrong by it until byte counters lost their
masks (`crates/opt/src/bytes.rs`), which would have made Loom's
`loom_animation` step the wrong slot; both came in together. Now
every instruction that writes X, Y or A ends the note about it, in the one
function that emits them all.

### F57. A macro defined again was an error (f224a2f, all)

Test: `t1-pp/directive/redefined-is-a-warning.c`; found by the test games
(`testbed/games`). PVSnesLib's `map.h` and `object.h` define `T_EMPTY`,
`T_LADDER` and others. A game with its own `T_EMPTY` compiles with 816-tcc,
with a warning, as it would with gcc and clang; loomcc stopped. It warns now.

### F58. Waiting for a plain variable that the VBlank handler sets never ended (2101ee8, rom)

Tests: `t5-snes/nmi/plain-variables.c`, `t5-snes/nmi/set-in-assembly.c`. With
`u8 ready;` set in the handler, `while (!ready);` read the variable once, before
the loop, and then waited for ever. So did loops on variables of the library
(`snes_vblank_count`). C allows it, as the variables are not `volatile`, but
816-tcc reads them each time and PVSnesLib's own headers declare them plain.
loomcc now finds the variables that code run by an interrupt writes (or hands
out the address of) and those defined in assembly, and reads them where the
program does. A loop that only waits always reads what it waits for.

### F59. A pointer moved below the start of its bank read the next bank (6cd7c29, rom)

Test: `t5-snes/pointer/before-the-bank.c`; found when PVSnesLib's `malloc` was
compiled with loomcc for the first time. Its heap starts at $7F0000, and
`p - 2 + n` with `p` there and `n` in Y became `[p-2],y`. The CPU adds Y in 24 bits, so
that addresses bank $80. The same went for `memory - 0x9000 + n`, a constant of
+$7000 in 16 bits. Only offsets of less than $2000 are left to the CPU
now; with others the address is worked out in 16 bits first.

### F63. `float` was an error (all)

Tests: `t4-exec/float/`. Floating-point numbers were only worked out in
initialisers of static variables. 816-tcc has them at run time too, with
routines in PVSnesLib's `libm.asm`; a project that used one `float` did not
compile with loomcc. Now `crates/driver/runtime/float.c` has the arithmetic, in
IEEE single precision, and `math.c` the functions. Both were compared with a
PC's own: the arithmetic in 60 million random cases of each kind, bit for bit
(but numbers below 2^-126, which are 0 here); the functions are within 4 units in
the last place, `pow` within 70.

### F62. `#pragma pack` was ignored (all)

Test: `t4-exec/struct/pragma-pack.c`. 816-tcc follows it, so a packed structure
had another layout for the C than for the assembly made for 816-tcc. (It ignores
`__attribute__((packed))`; loomcc does the same, and now says so.)

### F61. Half of a 32-bit copy was written over its source (3c3ba44, rom)

A copy and what it copies need not be kept apart, so that they can share a
home. For two words the allocator also took homes that share one: copying
`$00/$02` to `$02/$04` writes the low word over the high one before that is
read. Now both words are shared or none, and the runner's `LOOMCC_CHECK_IR=1`
checks the homes of every value in every test. Test:
`t7-random/corpus/shapes-96004.c`. Found by a random program.

### F60. A call that did not fit the function ended in an internal error (6cd7c29, all)

Test: `t4-exec/call/declared-otherwise.c`. A file that calls `malloc` without a
declaration takes it for a function that returns `int`. If another file of the
program defines it, the two disagreed in the IR. Arguments and results
are converted now, with a warning.

### In the host reference

`host16/fixup.py` took a copy of the first member of a global for a copy of the
whole object, so the reference overwrote what follows the member. Test:
`t4-exec/struct/copy-first-member.c`; loomcc was right. Found by the racing
game.

### Extensions taken from 816-tcc

PVSnesLib's examples, and so the games that started from them, use three
things that are not C. loomcc takes them with a warning: `&(array + 1)` for
`array + 1`, `++(u8)x` where `x` is a `u8`, and a function defined without a
return type. Test: `t3-sema/pvsneslib/tcc-extensions.c`.
