# Using loomcc in a PVSnesLib project

loomcc replaces 816-tcc for a project's C. PVSnesLib's library, its tools, the
assembler, the linker and your own assembly stay as they are. Tested with
PVSnesLib 4.6.0 and 4.8.0: all 72 examples of 4.8.0 build and draw the same
final picture as with 816-tcc.

## Set up

1. Put `loomcc` on the `PATH` (or set `LOOMCC=/path/to/loomcc`).
2. In the project's Makefile, replace

   ```make
   include ${PVSNESLIB_HOME}/devkitsnes/snes_rules
   ```

   with

   ```make
   include /path/to/loomcc/pvsneslib/loomcc_rules
   ```

3. `make clean && make`.

loomcc compiles all the C files of the project together, which is where much of
its speed comes from, so a change to one compiles them all (well under a
second for most games). To pass options, put for example
`LOOMCCFLAGS := -O1 -Wno-pointer-sign` before the `include`.

The rules also show loomcc the project's `.asm` files. A C function that none
of them names can only be called from C, so loomcc may inline it everywhere and
drop it, as if it were `static`. If something else calls a C function by name,
such as an `.obj` file you link, the linker reports it as missing: add
`--export=name` to `LOOMCCFLAGS`.

To go back to 816-tcc, put the old `include` line back.

## What differs from 816-tcc

| | 816-tcc | loomcc |
|---|---|---|
| `long` | 16 bits | **32 bits** |
| `long long` (PVSnesLib's `u32`, `s32`) | 32 bits | 32 bits |
| constant arithmetic such as `40000 + 30000` | partly in 32 bits | 16-bit `int`, as C has it |
| local variables | on the stack | in fixed RAM, except in recursive functions |
| variables without an initial value | cleared only in part at start-up | always 0 |

Use the `u8`, `u16`, `u32`, ... types and the first row does not matter.

loomcc is stricter: it reports code that is not valid C. Three habits of
816-tcc code are accepted with a warning: `&(array + 1)`, `++(u8)x` where `x` is
a `u8` already, and a function without a return type.

**Not supported**, with an error: `float` and `double`, variable-length arrays,
inline assembly (816-tcc has none either; use an `.asm` file).

## Interrupts

A function keeps its local variables in fixed RAM, so an interrupt must not run
the same copy of a function that it interrupts. loomcc takes care of this: it
finds the VBlank handler and gives it its own copies of everything it calls.
It knows a handler from

- `nmiSet(my_handler);`
- `nmi_handler = my_handler;`
- `#pragma loomcc interrupt(my_handler)`

If it warns that it cannot tell which function becomes the handler, add the
pragma to the file that defines it. Any other way to run C from an interrupt
(your own IRQ code in assembly) needs the pragma too.

Variables that a handler writes, and PVSnesLib's own such as
`snes_vblank_count`, are read again each time the program reads them, even if
they are not `volatile`. Declaring your own `volatile` is still better: it says
so to the reader, and to other compilers.

A handler may also call assembly that calls back into C, as long as the direct
page is still the one PVSnesLib set for the handler.

## Assembly

The calling convention is 816-tcc's, in both directions: arguments on the
stack, first one at `4,s` (bytes take one byte), the result in `tcc__r0` (and
`tcc__r0h` for pointers, `tcc__r1` for the high word of a 32-bit number), 16-bit
A/X/Y and data bank `$7e` at every call. C functions and variables have
their C names, except `static` ones.

- C functions that assembly calls must not be `static`.
- Assembly may call back into C; `loomcc_rules` tells loomcc which functions.
- Assembly must not count on the value of `tcc__r0` to `tcc__r10` across a call
  to C, as with 816-tcc.

## Size and memory

- Constant tables can fill many banks; one object must fit in one bank (32 KB,
  64 KB with HiROM).
- Initialised variables are copied to RAM from one bank. Make tables that do
  not change `const`: they then stay in ROM.
- A function larger than a bank is split, with a warning. Only one that has
  more than a bank of code without a branch is an error.

## When something is wrong

Compile with `LOOMCCFLAGS := -O0 -Wno-pointer-sign`. If that changes the
program's behaviour, it is probably a bug in loomcc (or something the C
standard leaves undefined, such as an uninitialised variable): please report
it with the smallest file that shows it.

`loomcc-emu` can help to compare two builds: `loomcc-emu run game.sfc --frames
600 --ppm screen.ppm` draws the last frame, and stops at writes to ROM, wild
jumps and other faults.
