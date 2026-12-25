# loomcc

loomcc is a C compiler for SNES games, written from scratch in Rust. It
targets the WDC 65816. It makes a ROM by itself, from C and assembly files, or
emits WLA-DX assembly that links beside objects from 816-tcc (PVSnesLib's
compiler), PVSnesLib's crt0 and libc, and hand-written assembly. It was written to make the C in the SNES games made
with Loom (a game-making tool, not yet public) run faster than it does
through 816-tcc: Loom's runtime, its generated tables and the game's own
hooks.

It is a *whole-program* compiler: every C unit of a game goes in at once,
so it can inline across units, give each function a static frame in WRAM
instead of a stack frame, and keep values in direct page and X/Y. Functions
other code can call keep 816-tcc's calling convention, so either compiler
(or hand assembly) can call the other.

## Use it in a PVSnesLib project

Put `loomcc` on the `PATH` and change one line of the project's Makefile:

```make
include /path/to/loomcc/pvsneslib/loomcc_rules    # was: ${PVSNESLIB_HOME}/devkitsnes/snes_rules
```

[docs/PVSNESLIB.md](docs/PVSNESLIB.md) has the details: what differs from
816-tcc, interrupts, assembly, limits.

## Use it alone

loomcc has an assembler and a linker of its own, which read PVSnesLib's sources
and the assembly of its projects. With nothing else installed:

```sh
git clone https://github.com/alekmaul/pvsneslib   # need not be built
export PVSNESLIB_HOME=$PWD/pvsneslib
loomcc game.c art.asm --title="MY GAME" -o game.sfc
```

Or without PVSnesLib: `--standalone` uses loomcc's own small library, with the C
functions that need no operating system, the hardware's registers and a text screen.

```c
#include <snesio.h>
#include <stdio.h>
int main(void) {
  snes_console();
  printf("Hello from C on the SNES!\n");
}
```

```sh
loomcc --standalone hello.c -o hello.sfc
```

It has copies to video memory, functions at lines of the screen, and music and sounds, too:
[docs/STANDALONE.md](docs/STANDALONE.md) says what is in it, and [examples/game](examples/game/game.c)
is a small game made with it.

## Status

loomcc is young (written from September 2026 on). PVSnesLib projects are its
first target; a toolchain of its own is the longer-term aim.

- All 72 examples of PVSnesLib 4.8.0 build and end on the same picture as with
  816-tcc.
- It builds a complete game made with Loom, which behaves identically to the
  816-tcc build (see Results).
- About 1,900 tests run on every change, most of the runnable ones also as ROMs
  in the emulator that is part of this repository, at every optimisation level.
  Random programs are compared with LLVM every night.
- Deliberate differences from 816-tcc: `long` is 32 bits (816-tcc's is 16);
  internal calls use their own convention (only entry points follow
  816-tcc's). Struct layout matches 816-tcc, and `long long` has its 32 bits.
- `float` and `double` are IEEE single precision, done in software.
- Not supported: 64-bit integers, variable-length arrays,
  and most GNU extensions. Each gives an error.
- `asm("...")` puts assembly between the C, and `#embed` a file's bytes into an
  array, or the tiles, map and palette made from a PNG picture; 816-tcc has neither.
- Known open issues are listed in
  [tests/docs/FINDINGS.md](tests/docs/FINDINGS.md).

## Results

From [docs/RESULTS.md](docs/RESULTS.md). Six whole games
([testbed/games](testbed/games/README.md)), played by a script with both compilers' builds,
need 0.31x the time for a tick that they need with the 816-tcc of PVSnesLib 4.8.0
(0.19x to 0.40x), and do the same in every tick.

32 benchmarks taken from Loom run the same C under both compilers and, for 24 of
them, the hand-written assembly that replaced that C in Loom:

| loomcc relative to | clocks | instructions | code + rodata bytes |
|---|---:|---:|---:|
| 816-tcc of PVSnesLib 4.8.0 (32 benchmarks) | 0.50x | 0.47x | 0.61x |
| hand assembly (24 pairs) | 1.00x | 1.02x | 1.12x |

All 32 produce identical results in every variant.

Loom's Cliffside sample, built entirely with loomcc (27 C units, Loom's
hand assembly unchanged), runs 28% fewer instructions per game tick than
the 816-tcc build (7,682 against 10,622 in Loom's own verification;
RESULTS.md records 7,956 against 11,284, -29.5%, on an earlier snapshot)
and is identical on the tick clock: the 108-byte state witness agrees at all
813 ticks and the sequence of presented frames is the same. Its C code is
0.49x the size.

## Building

```sh
cargo build --release      # Rust 1.85 or later
```

This builds `target/release/loomcc` (the compiler, which makes ROMs too),
`loomcc-emu` (the emulator), `loomcc-asm` (the assembler and linker alone), `loomcc-bench` (the benchmark driver) and `loomcc-tests` (the test
runner). `scripts/package.sh` packs a release.

### Using the driver

```sh
loomcc -I include src/*.c src/*.asm -o game.sfc
loomcc -S -I include src/*.c -o game.asm
```

All the C inputs of a program go on one command line. An output that ends in
`.sfc` or `.smc` is a ROM; `-S` writes a single `.asm` for `wla-65816`. `loomcc --help` lists the modes and options. The
standard headers a freestanding compiler has, and declarations for PVSnesLib's
libc, are built in. The design and the interop rules are in
[docs/PLAN.md](docs/PLAN.md) §4, §5 and §5b.

### Environment

The compiler needs none of these; the tests and benchmarks use them.

| variable | used for | default |
|---|---|---|
| `PVSNESLIB_HOME` | PVSnesLib and devkitsnes (816-tcc, wla-65816, wlalink, headers) | `~/Library/Loom/Toolchains/v0/artifacts/pvsneslib` |
| `LOOMCC` | the loomcc binary the tests and benchmarks run | `target/release/loomcc` |
| `LLVM_BIN` | LLVM tools (`lli`) for the 16-bit-int reference | found on `PATH` |

`testbed/pvsneslib/build.sh DIR` fetches and builds the PVSnesLib version that
CI uses, in about half a minute.

## Tests

```sh
cargo test --release
```

runs the unit tests and the testbed front-end checks. Those that need
816-tcc, PVSnesLib's headers or clang skip when they are not installed.

The conformance and torture suite lives in [tests/](tests/README.md): about
1,900 annotated C files in seven tiers (preprocessor, parser, semantics, IR
execution, SNES ROM execution, Loom's own C, random programs), checked
against loomcc and, optionally, against clang, a 16-bit-`int` clang and
816-tcc as references.

```sh
tests/run-tests --tier t1                      # one tier
tests/run-tests --tier t1,t2,t3,t4 --modes E,syntax,ir   # no toolchain needed
tests/run-tests                                # everything that applies
testbed/pvsneslib/examples.py                  # PVSnesLib's examples, against 816-tcc
testbed/games/play.py                          # six games, played against 816-tcc's builds
testbed/asm/compare.py statements              # the assembler, against WLA-DX
testbed/harness/check.py                       # benchmarks: results, size, instructions
```

Whatever builds ROMs needs `PVSNESLIB_HOME`; they run in `loomcc-emu`. No GPL
or LGPL code is in the repository. The external suites (GCC torture and dg
tests, TinyCC's tests2, c-testsuite including its TinyCC-derived tests,
LLVM's single-source tests) are downloaded at pinned revisions and wrapped:

```sh
tests/external/fetch.sh c-testsuite
tests/external/wrap-suite.py --from-list c-testsuite
tests/run-tests tests/external/fetched/wrapped-c-testsuite
```

Unfetched suites report UNSUPPORTED. See
[tests/docs/SOURCES.md](tests/docs/SOURCES.md) and
[THIRD_PARTY.md](THIRD_PARTY.md).

## Layout

```
crates/pp       loomcc-pp      lexer and C17 preprocessor
crates/picture  loomcc-picture tiles, maps and palettes from PNG files, for #embed
crates/sound    loomcc-sound   sounds and songs from WAV and MOD files, for #embed
crates/parse    loomcc-parse   recursive-descent parser to an AST
crates/sema     loomcc-sema    types, 816-tcc-compatible layout, constant evaluation
crates/ir       loomcc-ir      IR (CFG over typed virtual registers), lowering, interpreter
crates/opt      loomcc-opt     optimiser, including whole-program passes (inlining)
crates/w65816   loomcc-w65816  65816 back end: instruction selection, allocation, WLA-DX
crates/asm      loomcc-asm     assembler and linker for WLA-DX's syntax
crates/driver   loomcc         the command-line driver and its headers
crates/emu      loomcc-emu     SNES emulator for tests: runs ROMs without a window, reports faults
crates/bench    loomcc-bench   benchmark runner and RESULTS tables
pvsneslib/      loomcc_rules, the make rules for PVSnesLib projects
testbed/        benchmarks (C, drivers, hand-asm pairs), Loom's C corpus, harness
tests/          the conformance and torture suite and its runner (tests/runner)
docs/           PVSNESLIB.md (user guide), PLAN.md (design and log), RESULTS.md (measurements), results/
```

- [docs/PLAN.md](docs/PLAN.md): the design, 816-tcc's ABI, and the running log of decisions
- [docs/RESULTS.md](docs/RESULTS.md): benchmark and Cliffside measurements
- [testbed/README.md](testbed/README.md) and [testbed/bench/README.md](testbed/bench/README.md): the corpus and the benchmark harness
- [tests/README.md](tests/README.md), [tests/docs/](tests/docs/): the suite, its plan, findings and divergences

## Licence

MIT (see [LICENSE](LICENSE)). The repository also contains third-party test
code and Loom's C under their own terms; see [THIRD_PARTY.md](THIRD_PARTY.md).
