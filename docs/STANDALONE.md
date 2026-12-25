# Programs without PVSnesLib

`loomcc --standalone` makes a ROM from C (and assembly) with nothing else installed:

```
loomcc --standalone game.c -o game.sfc
```

It has start-up code, the parts of the C library that make sense on a SNES, and
`<snesio.h>`. What a program does not use of them is not in its ROM. Compared with
PVSnesLib there is no sound and no map or sprite engine: the
program works with the hardware, or brings its own.

[examples/hello](../examples/hello/hello.c) is a first program;
[examples/picture](../examples/picture/picture.c) shows a picture and a sprite from PNG files,
which `#embed` converts: see [Pictures](PVSNESLIB.md#pictures).

## Start and end

`main` starts with all RAM, video memory and colours 0, the objects out of sight, the
screen off (`INIDISP` is `0x8f`) and an interrupt at each vertical blanking. When it returns,
or calls `exit` or `abort`, the program stops there and the picture stays.

The options for the ROM are those of [PVSnesLib projects](PVSNESLIB.md#without-the-makefile-or-without-wla-dx):
`-H`, `--slowrom`, `--sram=KB`, `--pal`, `--title=TEXT`. `__LOOMCC_STANDALONE__` is defined.

## `<snesio.h>`

| | |
|---|---|
| `INIDISP`, `BGMODE`, `VMADD`, `CGDATA`, ... | the hardware's registers, by their usual names; `DMAP(n)`, `A1T(n)`, ... for DMA channel `n` |
| `SNES_RGB(r, g, b)` | a colour, each part 0 to 31 |
| `snes_wait()` | waits for the next vertical blanking |
| `snes_frames` | counts them |
| `snes_pad[2]`, `snes_pressed[2]` | buttons held (`PAD_A`, `PAD_START`, ...), and those that went down between the last two `snes_wait()`s |
| `snes_on_vblank(f)` | calls `f` in each vertical blanking; 0 for none |
| `snes_to_vram`, `snes_to_cgram`, `snes_to_oam`, `snes_fill_vram` | copies by DMA, in vertical blanking or with the screen off |
| `snes_console()`, `snes_at(x, y)` | a text screen for `printf`, 32 characters by 28 |

A loop for a game:

```c
for (;;) {
  tick();               /* move things; write tables in RAM */
  snes_wait();          /* and now, in vertical blanking: */
  snes_to_oam(objects);
}
```

The function given to `snes_on_vblank` interrupts the rest of the program at any point. It
may call any function (loomcc gives the interrupt copies of its own), but data that both
use has to be `volatile` and be ready to be read half-written. The interrupt also uses
DMA channel 7 if the text screen changed.

## The C library

- `<string.h>`: `memcpy memmove memset memcmp memchr strlen strcmp strncmp strcpy strncpy
  strcat strncat strchr strrchr strstr`
- `<stdlib.h>`: `malloc calloc realloc free` (from what the program's variables leave of
  bank $7F, up to 64 KB), `qsort` (does not recurse), `strtol atoi atol abs labs rand
  srand exit abort`
- `<stdio.h>`: `printf vprintf fprintf puts putchar sprintf snprintf vsprintf vsnprintf`, with all of
  C's formats but those for floating point. They write a character at a time with
  `putchar`; a program may define its own.
- `<stdint.h> <stddef.h> <stdbool.h> <limits.h> <stdarg.h> <assert.h>`

A program may define any of these functions itself; then its own is used.

## Assembly

`.asm` files go on the same command line, in WLA-DX's syntax, and start with
`.include "hdr.asm"`, which loomcc makes up. Functions follow 816-tcc's calling convention: 16-bit
registers, arguments from `4,s` up, the result in `tcc__r0` (and `tcc__r1` for the upper
half of a `long`, `tcc__r0h` for a pointer's bank).

## Not there yet

Sound, IRQs at a line of the screen (HDMA works through the registers), the mouse and
other controllers.
