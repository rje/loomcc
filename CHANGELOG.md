# Changelog

## Unreleased (0.1.0)

First release for PVSnesLib projects.

- `pvsneslib/loomcc_rules` builds a PVSnesLib project's C with loomcc; see
  [docs/PVSNESLIB.md](docs/PVSNESLIB.md). All 72 examples of PVSnesLib 4.8.0
  work.
- `loomcc game.c art.asm -o game.sfc` makes a ROM, with an assembler and a linker
  of loomcc's own (`crates/asm`) that read PVSnesLib's sources; neither WLA-DX nor
  a built PVSnesLib is needed. `LOOMCC_LINK=1` does it in a project's Makefile. All
  72 examples and the six games work this way.
- `--standalone` makes a ROM without PVSnesLib: loomcc's own start-up code, `<string.h>`,
  `<stdlib.h>` and `<stdio.h>`, and `<snesio.h>` with the registers, joypads (also five),
  mice, DMA and a text screen, functions at lines of the screen, and music and sounds from MOD and WAV files; see [docs/STANDALONE.md](docs/STANDALONE.md).
- `asm("...")` between the C, with the program's own names, and `#embed` for files as
  data.
- `#embed` converts PNG pictures: `loomcc::tiles(4)`, `loomcc::map(4)`, `loomcc::palette(4)` and
  others; see [docs/PVSNESLIB.md](docs/PVSNESLIB.md#pictures).
- One self-contained program: the standard headers are built in. New options:
  `-MMD`, `-MF`, `-w`, `-Werror`, `-Wno-pointer-sign`, `--entry`, `--help`,
  `--version`; 816-tcc's `-F` and `-H`.
- `long long` has 32 bits, as 816-tcc's (PVSnesLib's `u32`).
- Functions with variable arguments can be defined.
- Source files need not be UTF-8.
- The preprocessor follows C23 for `__VA_OPT__` and for rescanning.
- An array declared twice with different sizes, as by code written for an older PVSnesLib,
  is a warning.
- `loomcc-emu`, a SNES emulator for tests, runs and checks compiled programs.
- Wrong code, link errors and other faults fixed: F40 to F63 in
  [tests/docs/FINDINGS.md](tests/docs/FINDINGS.md), and the older F3, F4,
  F20 and F36. More than a ROM bank of initialised RAM is still not possible,
  but now a clear error (F39).
- `--asm`, `--whole-program` and `--export`: loomcc knows what the program's
  assembly calls and treats all other functions as `static`. `loomcc_rules`
  uses them; PVSnesLib's examples have 21% fewer instructions for it.
- Mistakes that passed silently are reported: a name declared twice in a scope,
  duplicate parameters and members, incomplete types, and others (F33).
- Warnings about valid C that hardly ever means what it says, such as `k < 256` where `k` is
  a `u8`; see [docs/PVSNESLIB.md](docs/PVSNESLIB.md#what-differs-from-816-tcc).
- `-Os` makes smaller code than `-O2`.
- Loops with `u8` counters are as good as with `u16` ones: the counter is masked
  only where it can wrap. A call right before a return is a jump.
- `oamSet`, `oamSetXY`, `oamSetEx` and four more sprite functions of PVSnesLib are part of the code
  that uses them: a game that draws many sprites with them ran 1.9 times as fast.
  `-fno-builtin` calls the library's.
- `sprintf` and `consoleDrawText`, too, are loomcc's own: a number takes 2,200 cycles instead of
  33,800, and `%lu` shows all 32 bits.
- `rand` is, too: the same numbers in a third of the time.
- Shifts by 12 and more bits, and `a >> 1 | b << 15`, go through the carry.
- `__OPTIMIZE__` and `__OPTIMIZE_SIZE__` are defined as in gcc.
- 32-bit multiplication and division use the CPU's multiplier and divider and
  are several times as fast; `(long)x * y` of two words, signed or not, has a
  routine of its own that takes about 150 cycles. A game with a lot of
  fixed-point numbers needs a quarter of the time for a tick.
- Much faster code: the six games below need 40% less time for a tick than before these
  changes. Pointers that can only point at variables have 16 bits and go through an index register;
  loops over arrays of structures step a pointer or an offset, and test it, instead of counting
  beside it; a loop goes to its next round without jumping over its own code. Values and loads are
  reused instead of made again, also across branches; what no bit of a result depends on is not
  computed; `x >> 8` and its neighbours on 32-bit numbers move whole bytes; small local structures
  live in registers; range checks take one compare; signed `s8` counters are as good as `u8` ones;
  `n++` is one instruction where the CPU has one. Loops keep what their next round needs in A, X and
  Y where that saves time, by an estimate of how often each part runs; a copy and its source share a
  home; `x < 0 ? 1 : 0` and its like need no branches, `x >> n & 1` no loop; shifts by 5 to 8 swap
  the bytes; PVSnesLib's variables are known to be near. Small functions
  are copied into short loops; a loop along a row of a map, `row[x]` and `row[x + 1]`, steps one
  pointer; `map[y >> 4][x >> 4]` shifts each position once.
  Loops that fill or copy bytes move two at a time; `list[i] = list[j]` and `e[i].x += e[i].dx` have
  no detour through direct page, for `long` members too; `1 << (row * 4 + column)` is a look into a
  table; tests of small signed numbers, of `long` against constants, and of a signed byte's sign are
  one compare. What only a byte is stored of is worked out in 8 bits, together with the byte stores
  around it; the carry and the size of values are followed through a function, so that `clc`, `sec`
  and masks that change nothing go; a number that is in a register already is not loaded again; a
  product of two bytes uses the CPU's multiplier without a call.
  `(long)x * y >> 8` makes only the bytes that are kept; `a / b` next to `a % b` or `a - a / b * b` is
  one division; a word is added to a `long` as a word and a carry, `score += points`; `a[i] = a[i + 1]`
  is one index and two addresses; `map[row + x]` in a loop steps the sum; `*p++` steps the pointer after
  its use; a register of DMA channel `n`, `*(char *)(0x4300 + n * 16)`, is an indexed address.
  A `long` in memory is worked with where it is, without a copy in direct page; a value that a loop tests
  and mostly does not use is read again where it is used; `a > b` for signed numbers is one
  subtraction; a comparison behind another one of the same numbers asks only what is still open.
  An array in a function that is filled with constants and then only read, `(u8[]){0, 2, 4}[i]` too, is a
  table in ROM; what PVSnesLib's functions are given from memory goes from there to the stack; a `long`
  times 3, 10 or 60 is shifts and additions.
- `-g` labels the code with the lines of C it comes from, and `loomcc-emu run
  --profile game.sym` shows which functions and lines take the time; see
  [docs/PVSNESLIB.md](docs/PVSNESLIB.md#finding-what-is-slow).
- With `-g`, the symbol file of a ROM that loomcc makes has the line of C of each instruction, in
  wlalink's format for debuggers.
- C23's `enum name : type`, `constexpr`, `auto x = value`, `bool`, `true`, `false`, `nullptr` and declarations
  after labels; `aligned(n)` for variables.
- Floating point: `float` and `double` in IEEE single precision, with `<math.h>` and `<float.h>`. Only
  programs that use it at run time have the code for it.
- `#pragma pack` works as with 816-tcc: it was ignored without a word (F62).
- `--report=FILE` lists the size of each function, table and variable; `--listing=FILE` writes
  the assembly of a ROM.
- Six games ([testbed/games](testbed/games/README.md)) are played with both
  compilers' builds and compared tick by tick, with the new `loomcc-emu ticks`; its `--costs` writes
  the time spent at each address.
- A macro defined again with another text is a warning, as with other
  compilers.
- `loomcc-emu` reports a program that reads the multiplier or divider before
  the result is there.
- Long functions compile much faster (2,500 statements: 37 s to 1.7 s).
