/* PVSnesLib for the host reference: the machine is not there, so whatever
   only draws does nothing. */
#ifndef HOST_SNES_H
#define HOST_SNES_H
typedef unsigned char u8;
typedef signed char s8;
typedef unsigned short u16;
typedef signed short s16;
typedef unsigned long u32;
typedef signed long s32;
typedef volatile unsigned char vuint8;
typedef volatile unsigned short vuint16;

#define KEY_A 0x0080
#define KEY_B 0x8000
#define KEY_SELECT 0x2000
#define KEY_START 0x1000
#define KEY_RIGHT 0x0100
#define KEY_LEFT 0x0200
#define KEY_DOWN 0x0400
#define KEY_UP 0x0800
#define KEY_R 0x0010
#define KEY_L 0x0020
#define KEY_X 0x0040
#define KEY_Y 0x4000

extern u16 pad_keys[5];
extern u8 oamMemory[128 * 4 + 8 * 4];
#define padsCurrent(n) (pad_keys[n])
void WaitForVBlank(void);
void consoleCopySram(u8 *source, u16 size);
void consoleLoadSram(u8 *dest, u16 size);

/* Registers can be written, and forget. */
extern vuint8 host_register;
#define REG_BG1HOFS host_register
#define REG_BG1VOFS host_register
#define REG_BG2HOFS host_register
#define REG_BG2VOFS host_register
#define REG_M7A host_register
#define REG_M7B host_register
#define REG_M7C host_register
#define REG_M7D host_register
#define REG_M7X host_register
#define REG_M7Y host_register
#define REG_M7HOFS host_register
#define REG_M7VOFS host_register
#define REG_M7SEL host_register
#define REG_INIDISP host_register

#define NOTHING ((void)0)
#define setBrightness(a) NOTHING
#define setScreenOn() NOTHING
#define setScreenOff() NOTHING
#define setMode(a, b) NOTHING
#define setMode7(a) NOTHING
#define nmiSet(f) NOTHING
#define bgInitTileSet(a, b, c, d, e, f, g, h) NOTHING
#define bgInitMapTileSet7(a, b, c, d, e) NOTHING
#define bgSetGfxPtr(a, b) NOTHING
#define bgSetMapPtr(a, b, c) NOTHING
#define bgSetScroll(a, b, c) NOTHING
#define bgSetDisable(a) NOTHING
#define bgSetEnable(a) NOTHING
#define oamInitGfxAttr(a, b) NOTHING
#define dmaCopyVram(a, b, c) NOTHING
#define dmaCopyVram7(a, b, c, d, e) NOTHING
#define dmaCopyCGram(a, b, c) NOTHING
#define OBJ_SIZE8_L16 0
#define OBJ_SIZE8_L32 0
#define OBJ_SIZE16_L32 0
#define BG_MODE1 1
#define BG3_MODE1_PRIORITY_HIGH 8
#define BG_16COLORS 16
#define BG_4COLORS 4
#define SC_64x32 1
#define SC_64x64 3
#define SC_32x32 0
#endif
