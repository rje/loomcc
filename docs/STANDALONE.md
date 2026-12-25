# Programs without PVSnesLib

`loomcc --standalone` makes a ROM from C (and assembly) with nothing else installed:

```
loomcc --standalone game.c -o game.sfc
```

It has start-up code, the parts of the C library that make sense on a SNES, and
`<snesio.h>`. What a program does not use of them is not in its ROM. Compared with
PVSnesLib there is no map or sprite engine: the program works with the hardware, or brings its
own.

[examples/hello](../examples/hello/hello.c) is a first program;
[examples/picture](../examples/picture/picture.c) shows a picture and a sprite from PNG files,
which `#embed` converts: see [Pictures](PVSNESLIB.md#pictures).
[examples/sound](../examples/sound/sound.c) plays music and a sound, and
[examples/game](../examples/game/game.c) is a small game: a level that scrolls in front of hills, sprites, a status
bar, music and sounds. It takes a quarter of the CPU's time.

## Start and end

`main` starts with all RAM, video memory and colours 0, the objects out of sight, the
screen off (`INIDISP` is `0x8f`) and an interrupt at each vertical blanking. When it returns,
or calls `exit` or `abort`, the program stops there and the picture stays.

The options for the ROM are those of [PVSnesLib projects](PVSNESLIB.md#without-the-makefile-or-without-wla-dx):
`-H`, `--slowrom`, `--sram=KB`, `--pal`, `--title=TEXT`. `__LOOMCC_STANDALONE__` is defined. With
`-g`, a debugger can show [the lines of C](PVSNESLIB.md#finding-what-is-slow). `__attribute__((packed))` works
here: there is no 816-tcc to agree with.

## `<snesio.h>`

| | |
|---|---|
| `INIDISP`, `BGMODE`, `VMADD`, `CGDATA`, ... | the hardware's registers, by their usual names; `DMAP(n)`, `A1T(n)`, ... for DMA channel `n` |
| `SNES_RGB(r, g, b)` | a colour, each part 0 to 31 |
| `snes_wait()` | waits for the next vertical blanking |
| `snes_frames` | counts them |
| `snes_pad[2]`, `snes_pressed[2]` | buttons held (`PAD_A`, `PAD_START`, ...), and those that went down between the last two `snes_wait()`s |
| `snes_mouse(port, &x, &y)` | adds how far a mouse went to `x` and `y`; its buttons (`MOUSE_LEFT`, ...), 0 if there is none; `snes_mouse_speed(port, 0..2)` |
| `snes_five_pads(pads)` | five joypads, with the adapter in the second port; 0 if it is not there |
| `snes_on_vblank(f)` | calls `f` in each vertical blanking; 0 for none |
| `snes_on_line(line, f)` | calls `f` in each frame when the beam is about to draw that line of the picture, 0 to 223; 0 for none |
| `snes_to_vram`, `snes_to_cgram`, `snes_to_oam`, `snes_fill_vram` | copies by DMA, in vertical blanking or with the screen off |
| `snes_sounds(s, n)`, `snes_sound(k, l, r)` | brings sounds to the sound unit; plays number `k`, so loud on the left and on the right |
| `snes_music(song)`, `snes_music_volume` | plays a song |
| `snes_console()`, `snes_at(x, y)` | a text screen for `printf`, 32 characters by 28 |
| `snes_text(map, characters, attributes)` | the same on a layer of a game, for its status bar: only the rows that change are copied |

A loop for a game:

```c
for (;;) {
  tick();               /* move things; write tables in RAM */
  snes_wait();          /* and now, in vertical blanking: */
  snes_to_oam(objects);
}
```

With a mouse that may be in the first port:

```c
if (snes_mouse(0, &x, &y) & MOUSE_LEFT)   /* once after each snes_wait() */
  shoot(x, y);
```

The function given to `snes_on_vblank` interrupts the rest of the program at any point. It
may call any function (loomcc gives the interrupt copies of its own), but data that both
use has to be `volatile` and be ready to be read half-written. The interrupt also uses
DMA channel 7 if the text screen changed.

`snes_on_line` is for a picture in parts: a status bar that stays where it is while the rest
scrolls, or other colours below the water. Its function starts while the beam goes back to
the left, so what it writes to the registers at once (some five bytes; work numbers out before)
shows from that line on. It can call `snes_on_line` for the next place:

```c
static void below_the_bar(void)
{
  BG1HOFS = scroll;            /* both halves of the register */
  BG1HOFS = scroll >> 8;
  snes_on_line(0, bar);
}
static void bar(void)
{
  BG1HOFS = 0;
  BG1HOFS = 0;
  snes_on_line(32, below_the_bar);
}
```

(`snes_on_line(0, bar)` in `main` starts it.) It comes late if the function of `snes_on_vblank` is still
at work at that line, and a vertical blanking that begins while it runs only counts the frame.
It is the program's `NMITIMEN` then: do not write that register yourself. For something new on
each line there is HDMA.

## The C library

- `<string.h>`: `memcpy memmove memset memcmp memchr strlen strcmp strncmp strcpy strncpy
  strcat strncat strchr strrchr strstr`
- `<stdlib.h>`: `malloc calloc realloc free` (from what the program's variables leave of
  bank $7F, up to 64 KB), `qsort` (does not recurse), `strtol atoi atol abs labs rand
  srand exit abort`
- `<stdio.h>`: `printf vprintf fprintf puts putchar sprintf snprintf vsprintf vsnprintf`, with all of
  C's formats but those for floating point. They write a character at a time with
  `putchar`; a program may define its own.
- `<math.h>`, in single precision, and `<float.h>`; see
  [Floating point](PVSNESLIB.md#what-differs-from-816-tcc) for what it costs
- `<stdint.h> <stddef.h> <stdbool.h> <limits.h> <stdarg.h> <assert.h>`

A program may define any of these functions itself; then its own is used.

## Assembly

`.asm` files go on the same command line, in WLA-DX's syntax, and start with
`.include "hdr.asm"`, which loomcc makes up. Functions follow 816-tcc's calling convention: 16-bit
registers, arguments from `4,s` up, the result in `tcc__r0` (and `tcc__r1` for the upper
half of a `long`, `tcc__r0h` for a pointer's bank).

## Sounds and music

`#embed` turns WAV files into the sound chip's format, and MOD files (most music trackers can
write them) into sounds and a song:

```c
static const uint8_t sounds[] = {
#embed "tune.mod" loomcc::sounds
  ,
#embed "jump.wav" loomcc::sounds
};
static const uint8_t tune[] = {
#embed "tune.mod" loomcc::song
};

snes_sounds(sounds, sizeof sounds);   /* once; 1/30 second for each KB */
snes_music(tune);
...
snes_sound(32, 60, 60);               /* a MOD file has 31: this is jump.wav */
```

[examples/sound](../examples/sound/sound.c) is a whole program. To know:

- **Room.** The sound unit takes 62 KB, 9 bytes for 16 samples, and 56 sounds. An array has
  32 KB at most without `-H`; `snes_more_sounds` brings the rest from a second one, made with
  `limit(32000)` for the first and `loomcc::offset(32000)` for the second. Sounds that no pattern
  of the MOD file plays are left out (their numbers stay).
- **WAV files** have 8 to 32 bits and any number of samples in a second; 8,000 to 16,000 are
  usual, and more than 128,000 cannot be played. Two channels become one. A loop in the file is
  kept. A loop whose length is not a multiple of 16 samples is written several times until it
  is: choose one that is.
- **MOD files** have 31 samples and 1 to 8 channels. All effects work but E0, E3, E4, E7 and EF. A
  sound that starts in the middle (9xx) can begin with a click.
- **Time.** `snes_wait()` plays the music before it waits, so a program needs to call it in each
  frame. If a frame takes longer, the music catches up. Four channels take some 5% of the CPU's
  time; the song stays in ROM, and the sound unit's memory is all for the sounds.
- **Voices.** The music has the first ones, a sound the next of the others. If the music has all
  eight, a sound takes the last one until the next note there.
- `loomcc-emu run game.sfc --frames 1200 --wav game.wav` writes what one hears.
- `--pad`, `--pad2` and `--mouse 60=3:-1,90=0:0:L` play it (at frame 60 the mouse begins to go 3 to
  the right and 1 up in each frame, at 90 it stops and its left button is held).

For PVSnesLib there is its own `smconv`; these functions are not for it.

## Not there yet

The mouse and other controllers.
