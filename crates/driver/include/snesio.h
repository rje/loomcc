/* The SNES for programs made with loomcc --standalone: the hardware's
   registers by their usual names, and loomcc's own small set of functions. */
#ifndef __LOOMCC_SNESIO_H
#define __LOOMCC_SNESIO_H
#ifndef __LOOMCC_STANDALONE__
#error "<snesio.h> is for programs made with loomcc --standalone"
#endif
#include <stdint.h>

/* Counts the frames; never reset. */
extern volatile uint16_t snes_frames;
/* The buttons held on both joypads, as of the last frame. */
extern volatile uint16_t snes_pad[2];
/* The buttons that went down between the last two snes_wait()s. */
extern uint16_t snes_pressed[2];
#define PAD_B 0x8000u
#define PAD_Y 0x4000u
#define PAD_SELECT 0x2000u
#define PAD_START 0x1000u
#define PAD_UP 0x0800u
#define PAD_DOWN 0x0400u
#define PAD_LEFT 0x0200u
#define PAD_RIGHT 0x0100u
#define PAD_A 0x0080u
#define PAD_X 0x0040u
#define PAD_L 0x0020u
#define PAD_R 0x0010u

/* A mouse in port 0 or 1: adds to *x and *y how far it went to the right and down
   since the last time (the first time turns it on, and adds nothing). Returns the
   buttons held, and MOUSE_THERE; 0 if there is no mouse. Each mouse then takes 3 of
   the 37 lines of a vertical blanking. */
uint8_t snes_mouse(uint8_t port, int16_t *x, int16_t *y);
#define MOUSE_LEFT 1
#define MOUSE_RIGHT 2
#define MOUSE_THERE 0x80
/* 0 (slow) to 2: how far it says that it went. It takes a few frames. */
void snes_mouse_speed(uint8_t port, uint8_t speed);
/* Five joypads, with the adapter (Multitap, Super Multitap) in the second port:
   the buttons held now. Returns 0 if it is not there; then only the first two are
   read. It takes the time of some 20 lines of the picture (a
   thirteenth of a frame), and is not for a program with a mouse. */
uint8_t snes_five_pads(uint16_t pads[5]);

/* Waits for the next vertical blanking: video memory can be written then. */
void snes_wait(void);
/* Calls a function at the start of each vertical blanking (0: none). A blanking
   that comes while the function still runs, or in the middle of a copy below,
   only counts as a frame. */
void nmiSet(void (*handler)(void));
#define snes_on_vblank(handler) nmiSet(handler)

/* Calls a function in each frame when the beam is about to draw a line of the
   picture, 0 to 223 (0 for the function: no more). What it writes to the
   registers at once, five bytes or so, shows from that line on. It may call
   snes_on_line for the next line; from the last one, for the first. */
void snes_on_line(uint8_t line, void (*handler)(void));

/* A text screen: white on black, 32 characters by 28, on layer 1 in mode 0.
   Then printf, puts and putchar write there (at the next vertical blanking);
   a program with a putchar of its own has them write where it wants. */
void snes_console(void);
/* The same for a layer of the program's own, for example the third one of mode
   1: puts the characters and the map at these words of video memory (while the
   screen is off), and leaves the rest to the program. Characters are of color
   1. `attributes` go into each word of the map: + 0x2000 in front, + 0x400 *
   the palette. The layer finds the characters if its tiles begin at a multiple of
   0x1000 words. */
void snes_text(uint16_t map, uint16_t characters, uint16_t attributes);
void snes_at(uint8_t column, uint8_t row);

/* Sounds, from WAV files or from a MOD file:

     static const uint8_t sounds[] = {
     #embed "tune.mod" loomcc::sounds
       ,
     #embed "jump.wav" loomcc::sounds
     };
     static const uint8_t tune[] = {
     #embed "tune.mod" loomcc::song
     };

   snes_sounds(sounds, sizeof sounds) brings them to the sound unit, which has
   room for 62 KB; that takes some 1/30 of a second for each KB. They count from
   1; a MOD file has 31, so that jump.wav is number 32 here. 56 can be there. */
void snes_sounds(const void *sounds, uint16_t bytes);
/* The bytes after those: an array has 32 KB at most (64 KB with -H), and a MOD
   file can have more, for example 40 KB with `limit(32000)` behind the first
   loomcc::sounds and `loomcc::offset(32000)` behind a second. */
void snes_more_sounds(const void *sounds, uint16_t bytes);
/* Plays a sound, 0 to 127 loud on the left and on the right; two at 127
   are too much together. Returns its voice, for snes_sound_stop (or 8: there is no
   such sound). Eight can play at a time, less the channels of the music. */
uint8_t snes_sound(uint8_t number, uint8_t left, uint8_t right);
void snes_sound_stop(uint8_t voice);
/* Plays a song from its beginning, again and again; 0: none. snes_wait() keeps it
   going, before it waits. The sounds of its MOD file have to be the first of snes_sounds(). */
void snes_music(const void *song);
/* 0 to 64; snes_music() sets it to 64. */
extern uint8_t snes_music_volume;

/* Copies by DMA, in vertical blanking or while the screen is off (INIDISP =
   0x80). `from` may not cross the end of a bank; 0 bytes are 65536. */
void snes_to_vram(uint16_t word_address, const void *from, uint16_t bytes);
void snes_to_cgram(uint8_t color, const void *from, uint16_t bytes);
/* The 544 bytes of the object table. */
void snes_to_oam(const void *from);
void snes_fill_vram(uint16_t word_address, uint16_t value, uint16_t words);

#define SNES_RGB(r, g, b) ((uint16_t)((r) | (g) << 5 | (b) << 10))
#define SNES_REG8(a) (*(volatile uint8_t *)(a))
#define SNES_REG16(a) (*(volatile uint16_t *)(a))

/* The picture ($2100) and the sound CPU ($2140) */
#define INIDISP SNES_REG8(0x2100)
#define OBSEL SNES_REG8(0x2101)
#define OAMADDL SNES_REG8(0x2102)
#define OAMADDH SNES_REG8(0x2103)
#define OAMDATA SNES_REG8(0x2104)
#define BGMODE SNES_REG8(0x2105)
#define MOSAIC SNES_REG8(0x2106)
#define BG1SC SNES_REG8(0x2107)
#define BG2SC SNES_REG8(0x2108)
#define BG3SC SNES_REG8(0x2109)
#define BG4SC SNES_REG8(0x210a)
#define BG12NBA SNES_REG8(0x210b)
#define BG34NBA SNES_REG8(0x210c)
#define BG1HOFS SNES_REG8(0x210d)
#define BG1VOFS SNES_REG8(0x210e)
#define BG2HOFS SNES_REG8(0x210f)
#define BG2VOFS SNES_REG8(0x2110)
#define BG3HOFS SNES_REG8(0x2111)
#define BG3VOFS SNES_REG8(0x2112)
#define BG4HOFS SNES_REG8(0x2113)
#define BG4VOFS SNES_REG8(0x2114)
#define VMAIN SNES_REG8(0x2115)
#define VMADDL SNES_REG8(0x2116)
#define VMADDH SNES_REG8(0x2117)
#define VMDATAL SNES_REG8(0x2118)
#define VMDATAH SNES_REG8(0x2119)
#define M7SEL SNES_REG8(0x211a)
#define M7A SNES_REG8(0x211b)
#define M7B SNES_REG8(0x211c)
#define M7C SNES_REG8(0x211d)
#define M7D SNES_REG8(0x211e)
#define M7X SNES_REG8(0x211f)
#define M7Y SNES_REG8(0x2120)
#define CGADD SNES_REG8(0x2121)
#define CGDATA SNES_REG8(0x2122)
#define W12SEL SNES_REG8(0x2123)
#define W34SEL SNES_REG8(0x2124)
#define WOBJSEL SNES_REG8(0x2125)
#define WH0 SNES_REG8(0x2126)
#define WH1 SNES_REG8(0x2127)
#define WH2 SNES_REG8(0x2128)
#define WH3 SNES_REG8(0x2129)
#define WBGLOG SNES_REG8(0x212a)
#define WOBJLOG SNES_REG8(0x212b)
#define TM SNES_REG8(0x212c)
#define TS SNES_REG8(0x212d)
#define TMW SNES_REG8(0x212e)
#define TSW SNES_REG8(0x212f)
#define CGWSEL SNES_REG8(0x2130)
#define CGADSUB SNES_REG8(0x2131)
#define COLDATA SNES_REG8(0x2132)
#define SETINI SNES_REG8(0x2133)
#define MPYL SNES_REG8(0x2134)
#define MPYM SNES_REG8(0x2135)
#define MPYH SNES_REG8(0x2136)
#define SLHV SNES_REG8(0x2137)
#define RDOAM SNES_REG8(0x2138)
#define RDVRAML SNES_REG8(0x2139)
#define RDVRAMH SNES_REG8(0x213a)
#define RDCGRAM SNES_REG8(0x213b)
#define OPHCT SNES_REG8(0x213c)
#define OPVCT SNES_REG8(0x213d)
#define STAT77 SNES_REG8(0x213e)
#define STAT78 SNES_REG8(0x213f)
#define APUIO0 SNES_REG8(0x2140)
#define APUIO1 SNES_REG8(0x2141)
#define APUIO2 SNES_REG8(0x2142)
#define APUIO3 SNES_REG8(0x2143)
#define OAMADD SNES_REG16(0x2102)
#define VMADD SNES_REG16(0x2116)
#define VMDATA SNES_REG16(0x2118)
#define RDVRAM SNES_REG16(0x2139)
/* Work RAM through a port */
#define WMDATA SNES_REG8(0x2180)
#define WMADDL SNES_REG8(0x2181)
#define WMADDM SNES_REG8(0x2182)
#define WMADDH SNES_REG8(0x2183)
/* The joypads, a bit at a time */
#define JOYSER0 SNES_REG8(0x4016)
#define JOYSER1 SNES_REG8(0x4017)
/* The CPU's own */
#define NMITIMEN SNES_REG8(0x4200)
#define WRIO SNES_REG8(0x4201)
#define WRMPYA SNES_REG8(0x4202)
#define WRMPYB SNES_REG8(0x4203)
#define WRDIVL SNES_REG8(0x4204)
#define WRDIVH SNES_REG8(0x4205)
#define WRDIVB SNES_REG8(0x4206)
#define HTIMEL SNES_REG8(0x4207)
#define HTIMEH SNES_REG8(0x4208)
#define VTIMEL SNES_REG8(0x4209)
#define VTIMEH SNES_REG8(0x420a)
#define MDMAEN SNES_REG8(0x420b)
#define HDMAEN SNES_REG8(0x420c)
#define MEMSEL SNES_REG8(0x420d)
#define RDNMI SNES_REG8(0x4210)
#define TIMEUP SNES_REG8(0x4211)
#define HVBJOY SNES_REG8(0x4212)
#define RDIO SNES_REG8(0x4213)
#define RDDIVL SNES_REG8(0x4214)
#define RDDIVH SNES_REG8(0x4215)
#define RDMPYL SNES_REG8(0x4216)
#define RDMPYH SNES_REG8(0x4217)
#define JOY1L SNES_REG8(0x4218)
#define JOY1H SNES_REG8(0x4219)
#define JOY2L SNES_REG8(0x421a)
#define JOY2H SNES_REG8(0x421b)
#define JOY3L SNES_REG8(0x421c)
#define JOY3H SNES_REG8(0x421d)
#define JOY4L SNES_REG8(0x421e)
#define JOY4H SNES_REG8(0x421f)
#define WRDIV SNES_REG16(0x4204)
#define HTIME SNES_REG16(0x4207)
#define VTIME SNES_REG16(0x4209)
#define RDDIV SNES_REG16(0x4214)
#define RDMPY SNES_REG16(0x4216)
#define JOY1 SNES_REG16(0x4218)
#define JOY2 SNES_REG16(0x421a)
#define JOY3 SNES_REG16(0x421c)
#define JOY4 SNES_REG16(0x421e)
/* DMA channel n, 0 to 7 (snes_to_... use channel 0) */
#define DMAP(n) SNES_REG8(0x4300 + 16 * (n))
#define BBAD(n) SNES_REG8(0x4301 + 16 * (n))
#define A1T(n) SNES_REG16(0x4302 + 16 * (n))
#define A1B(n) SNES_REG8(0x4304 + 16 * (n))
#define DAS(n) SNES_REG16(0x4305 + 16 * (n))
#define DASB(n) SNES_REG8(0x4307 + 16 * (n))
#define A2A(n) SNES_REG16(0x4308 + 16 * (n))
#define NTRL(n) SNES_REG8(0x430a + 16 * (n))

#endif
