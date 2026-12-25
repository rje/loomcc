# Using loomcc in a PVSnesLib project

loomcc replaces 816-tcc for a project's C. PVSnesLib's library, its tools and
your own assembly stay as they are, and so do the assembler and the linker, unless
you want loomcc to [do their work too](#without-the-makefile-or-without-wla-dx). Tested with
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
`LOOMCCFLAGS := -Os -Wno-pointer-sign` before the `include`. (`-Os` makes code
about 15% smaller and 10% slower than the default, `-O2`.)

The rules also show loomcc the project's `.asm` files. A C function that none
of them names can only be called from C, so loomcc may inline it everywhere and
drop it, as if it were `static`. If something else calls a C function by name,
such as an `.obj` file you link, the linker reports it as missing: add
`--export=name` to `LOOMCCFLAGS`. Variables that nothing uses are left out in the same
way, so a debugger does not find them.

To go back to 816-tcc, put the old `include` line back.

## Without the makefile, or without WLA-DX

loomcc can also assemble and link. It then builds PVSnesLib's library from its
sources, of which only what the game uses ends up in the ROM. PVSnesLib's
packages do not hold these sources, so `PVSNESLIB_HOME` (or `--pvsneslib=DIR`)
must be a clone of its repository. It need not be built.

```
loomcc -I src src/*.c src/*.asm --title="MY GAME" -o game.sfc
```

makes `game.sfc` and `game.sym`. The ROM is LoROM with FastROM unless you say `-H`
(HiROM) or `--slowrom`, and as large as it has to be. `--sram=8` adds 8 KB
of battery-backed memory, `--pal` makes it a European one. If the folder has a
`hdr.asm`, that counts instead, as with PVSnesLib's makefiles
(`--generated-header` ignores it). Pictures and sounds have to be converted
before, with PVSnesLib's tools or others.

In a project with a Makefile, `LOOMCC_LINK=1` before the `include` of `loomcc_rules`
does the same in place of `wla-65816` and `wlalink`, and leaves the rest
to the makefile. It is faster, and names the C function if something is missing.
`printf` and `malloc` of the library are then compiled by loomcc too.

The assembler reads the part of WLA-DX's language that PVSnesLib and its examples
use, and more, but not all of it; what it does not know is an error. The result
is the same to the byte as WLA-DX's for the games that loomcc is tested with. Unlike
WLA-DX, it reports two files that define the same name, and operands
that do not exist.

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

It also warns about valid C that hardly ever means what it says: a comparison that
the type decides (`u8 k; k < 256`), a shift by more bits than there are, `if (x = 3)`,
an index outside its array, a value read before there is one, a function that may end
without its result.

**Sprites**: `oamSet`, `oamSetXY`, `oamSetEx`, `oamSetVisible`, `oamSetAttr`, `oamSetGfxOffset` and
`oamFlip` do not call PVSnesLib. loomcc has these seven itself, puts them into the code around
them and leaves out what the arguments make needless; a sprite costs less than half as much. They
write the same bytes to `oamMemory`. If your PVSnesLib has changed ones, use `-fno-builtin`.
(`-O0` calls the library, too.)

**Text**: the same holds for `sprintf` and `consoleDrawText`. In a PVSnesLib as it is built and
released, `sprintf(s, "SCORE %05d", score)` takes 33,800 cycles, two thirds of a frame; loomcc's
takes 2,200. And `%lu` and `%ld` show only the lower 16 bits of a number there; loomcc's show all 32,
and know `%hhd` and the rest of C's formats but floating point.

`rand` gives the same numbers as PVSnesLib's in a third of the time.

**Floating point**: `float` and `double` are both IEEE single precision (816-tcc has them in 4 bytes
too, in another format, so assembly made for its floats does not fit), and loomcc's `<math.h>` has
`sqrtf`, `sinf`, `powf` and the rest. The CPU can do none of this: an addition or a multiplication
takes about 900 cycles, a division 2,400, a sine 13,500, of the 50,000 in a frame; and the
functions add 1 to 5 KB to a program, but only to one that uses them. Use them to fill
tables when a level starts, and fixed-point numbers in what runs each frame. With constants
it costs nothing: `(int)(1.5 * 256)` is the number 384.

**Not supported**, with an error: variable-length arrays.

Structures are laid out as 816-tcc does it, with `#pragma pack` too. `__attribute__((packed))` does
nothing, also as there, but loomcc warns if it would have made a difference.

Beyond C17 there are some things of C23 that suit the machine:

```c
enum state : u8 { IDLE, WALK, JUMP };      /* a member of this type takes a byte */
constexpr double GRAVITY = 0.35;           /* no variable: a name for a number */
v += (s16)(GRAVITY * 256);
__attribute__((aligned(256))) static u8 page[256];   /* for assembly that counts in the low byte */
```

and `auto x = value;`, `true`, `false`, `bool`, `nullptr`, `typeof`, `#embed`, `static_assert` without a text,
`= {}`, and declarations after labels.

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

### Between the C

```c
static u16 ticks;

void wait_a_frame(void)
{
    asm("inc ticks\n"
        "wai");
}
```

(816-tcc has no inline assembly: this is for programs that only loomcc compiles.)

- A, X and Y have 16 bits at the start. The assembly may change them, their widths
  and any variable. The data bank, the direct page and the stack must be as before at
  its end.
- It is a routine of its own that the C calls: 14 cycles more, and nothing else on the stack
  has a known place.
- It names global and `static` variables, functions and enumeration constants as C
  does. Local variables have no fixed address, so it cannot use them; copy
  them to a `static` one.
- Variables with an initial value are in bank `$7f` and constants in ROM: `lda.l`,
  not `lda` (loomcc warns).
- Outside functions, `asm("...");` is copied to the output as it is, so it needs its
  own `.SECTION`.

## Files as data

```c
const u8 tiles[] = {
#embed "tiles.pic"
};
const u16 map[] = {
#embed "level.map" loomcc::words
};
```

`#embed` is C23's: the file's bytes, separated by commas. `limit(N)`, `prefix(...)`,
`suffix(...)` and `if_empty(...)` are the standard's; `gnu::offset(N)` skips N bytes, and
`loomcc::words` makes 16-bit numbers, low byte first. The size is `sizeof tiles`,
and `-MMD` lists the file, so `make` notices when it changes.

### Pictures

`#embed` also converts PNG files, with no tool to run before the compiler:

```c
const u8 tiles[] = {
#embed "forest.png" loomcc::unique_tiles(4)
};
const u16 map[] = {
#embed "forest.png" loomcc::map(4)
};
const u16 palette[] = {
#embed "forest.png" loomcc::palette(4)
};
```

BITS is 2, 4 or 8: the bits of a pixel, as the layer's mode has them (sprites have 4).

| parameter | gives |
|---|---|
| `loomcc::tiles(BITS)` | bytes: all tiles of 8 by 8 pixels, row by row. For fonts, and for sprites: a sheet 128 pixels wide has the parts of large sprites where the SNES looks for them |
| `loomcc::unique_tiles(BITS)` | bytes: each tile once; one that is the mirror image of another is left out too |
| `loomcc::map(BITS)` | 16-bit numbers: for each place its tile among those, its palette, and how it is turned. Row by row, as wide as the picture |
| `loomcc::screens(BITS)` | the same for whole screens of 32 by 32 tiles, one after the other, as layers of 64 tiles want them |
| `loomcc::palette(BITS)` | 16-bit numbers: the colours |
| `loomcc::mode7` | 16-bit numbers: map and tiles of mode 7 for video memory from address 0 |

`map` and `screens` take the number of the first tile and of the first palette too, for a
picture whose tiles or colours do not go to the start: `loomcc::map(4, 256, 2)`.

- **A picture with a palette** (indexed) keeps its colours' numbers. With 4 bits, numbers 0 to
  15 are palette 0, 16 to 31 palette 1, and so on; a tile can only have colours of one. If the
  file's palette ends with the same colour again and again, `loomcc::palette` leaves those out.
- **An RGB picture** gets palettes made for it, up to 8. Colour 0, which one sees through, stands for
  its transparent pixels, or, if it has none, for the colour of the pixel in its upper left corner.
- What does not fit is an error that says which tile it is about. Colours lose their lowest three
  bits, as the SNES has 5 for each part.

## Size and memory

- Constant tables can fill many banks; one object must fit in one bank (32 KB,
  64 KB with HiROM).
- Initialised variables are copied to RAM from one bank. Make tables that do
  not change `const`: they then stay in ROM.
- A function larger than a bank is split, with a warning. Only one that has
  more than a bank of code without a branch is an error.

`--listing=game.txt` writes the assembly that a ROM of loomcc's own linker is made of.
`--report=sizes.txt` (in `LOOMCCFLAGS`) writes how many bytes each function,
table and variable takes, the largest first.

## Finding what is slow

Add `-g` and build again:

```make
LOOMCCFLAGS := -g -Wno-pointer-sign
```

The ROM stays the same to the byte, but `game.sym` now also has a label for each
line of C that code comes from. `loomcc-emu` plays the ROM without a window and shows
where the time goes:

```
loomcc-emu run game.sfc --frames 1200 --pad 60=start,70=,200=right \
    --profile game.sym --source src

  % of a frame  % of all  function
        11.44%     35.1%  main
         5.21%     16.0%  enemies_tick

  % of a frame  % of all  times a frame  line
         1.29%      4.0%           9.30  level.c:105 (blocked)   return level[y >> 4][x >> 4];
         1.03%      3.2%          11.96  actors.c:233 (enemies_tick) if (e->kind == NONE) continue;
```

A line of a function that was inlined has the name of the function it is in now. The
time includes that of interrupts and DMA. `--profile-from N` leaves out the first N
frames. Mesen shows the same labels, named `..._at_level_c_105_...`, in its debugger.

If loomcc also makes the ROM (`LOOMCC_LINK=1`, `--standalone`, or `loomcc -g game.c art.asm -o game.sfc`),
`game.sym` has the line of C of each instruction too, as `wlalink -A` writes it for assembly. A
debugger that reads this shows the C and can stop at its lines. `-O0` keeps the code in the order of the
source; with `-O2`, lines are mixed as they are in the ROM.

## When something is wrong

Compile with `LOOMCCFLAGS := -O0 -Wno-pointer-sign`. If that changes the
program's behaviour, it is probably a bug in loomcc (or something the C
standard leaves undefined, such as an uninitialised variable): please report
it with the smallest file that shows it.

`loomcc-emu` can help to compare two builds: `loomcc-emu run game.sfc --frames
600 --ppm screen.ppm` draws the last frame, and stops at writes to ROM, wild
jumps and other faults.
