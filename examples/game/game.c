/* A small game without PVSnesLib: catch the fireflies, find the door.

     loomcc --standalone game.c -o fireflies.sfc

   Left and right walk, B jumps, Start begins. The beetles only mind being jumped on. */
#include <snesio.h>
#include <stdio.h>
#include <string.h>

/* ---- What it is made of ---- */

static const uint8_t block_tiles[] = {
#embed "blocks.png" loomcc::tiles(4)
};
static const uint16_t block_palette[] = {
#embed "blocks.png" loomcc::palette(4)
};
static const uint8_t hill_tiles[] = {
#embed "hills.png" loomcc::unique_tiles(4)
};
static const uint16_t hill_map[] = {
#embed "hills.png" loomcc::map(4, 0, 1)
};
static const uint16_t hill_palette[] = {
#embed "hills.png" loomcc::palette(4)
};
static const uint8_t who_tiles[] = {
#embed "who.png" loomcc::tiles(4)
};
static const uint16_t who_palette[] = {
#embed "who.png" loomcc::palette(4)
};
static const uint8_t sounds[] = {
#embed "../sound/tune.mod" loomcc::sounds
  ,
#embed "../sound/jump.wav" loomcc::sounds
  ,
#embed "light.wav" loomcc::sounds
  ,
#embed "ouch.wav" loomcc::sounds
};
static const uint8_t tune[] = {
#embed "../sound/tune.mod" loomcc::song
};
enum { JUMP = 32, LIGHT, OUCH };

/* One letter for a block of 16 by 16: ground, earth, bricks, thorns, the door;
   and where fireflies, beetles and the fox (<) begin. */
enum { ROWS = 13, COLUMNS = 96 };
static const char level[ROWS][COLUMNS + 1] = {
  "                                                                                                ",
  "                                                                                                ",
  "                                                                           *                    ",
  "                                        *                                                       ",
  "                  *                    ===             * *                ===   *               ",
  "                                                                     *                          ",
  "         *       ===    *         *          *         ===      *            =    ===      *    ",
  "                                                                    ===                         ",
  "        ===            ===   *   ===       =====    *         =====       *              ==     ",
  "     *            *                                                                 *           ",
  "                                m      *  m       ggggg   *           m                       D ",
  "  <          *  m      ggg    gggggg       gggg   eeeeeggggggg  * gggggggg  * m   ggg    m    d ",
  "gggggggggg^^ggggggg^^ggeeeggggeeeeeeggg^^ggeeeeggeeeeeeeeeeeeeg^^geeeeeeeeg^^gggggeeegg^^gggggggg",
};

/* Video memory, in words. */
enum { FRONT = 0x0000, BACK = 0x0800, TEXT = 0x0c00, LETTERS = 0x1000, BLOCKS = 0x2000, HILLS = 0x3000, WHO = 0x6000 };
/* The rows of the status bar, in dots. */
enum { BAR = 16 };

/* ---- What moves ---- */

/* Places and speeds are in sixteenths of a dot. */
static struct {
  int16_t x, y, dx, dy;
  uint8_t on_ground, left, step, safe;
} fox;

static struct thing {
  uint16_t x;
  uint8_t y;
  uint8_t kind; /* 0: gone */
  int8_t dx;
} things[48];
enum { FIREFLY = 1, BEETLE = 2 };

static uint8_t count, caught, lights, lives;
static uint16_t camera, seconds;
static uint8_t blocks[ROWS][COLUMNS];

/* ---- To the screen ---- */

static union {
  struct {
    uint8_t x, y, tile, attributes;
  } at[128];
  uint8_t bytes[544];
} objects;
static uint8_t used;

/* Two columns of tiles for the front layer, and where they go. */
static uint16_t strip[2][2 * ROWS];
static uint16_t strip_to;
static uint8_t strip_ready;
/* The tables are complete: the next vertical blanking may show them. */
static volatile uint8_t ready;
/* Which layers there are below the bar. */
static volatile uint8_t layers;

static void below_the_bar(void) {
  TM = layers;
}

static void on_vblank(void) {
  /* The bar has the text alone. */
  TM = 0x04;
  if (!ready)
    return;
  snes_to_oam(&objects);
  if (strip_ready) {
    VMAIN = 0x81; /* downwards */
    VMADD = strip_to;
    DMAP(0) = 1;
    BBAD(0) = 0x18;
    A1T(0) = (uint16_t)(uint32_t)strip;
    A1B(0) = 0x7e;
    DAS(0) = sizeof strip[0];
    MDMAEN = 1;
    VMADD = strip_to + 1;
    DAS(0) = sizeof strip[0];
    MDMAEN = 1;
    strip_ready = 0;
  }
  BG1HOFS = camera;
  BG1HOFS = camera >> 8;
  BG2HOFS = camera >> 2;
  BG2HOFS = camera >> 10;
  ready = 0;
}

static void object(int16_t x, uint8_t y, uint8_t tile, uint8_t attributes) {
  uint8_t k = used, high;
  if (x <= -16 || x >= 256)
    return;
  used++;
  objects.at[k].x = x;
  objects.at[k].y = y;
  objects.at[k].tile = tile;
  objects.at[k].attributes = attributes;
  /* Large, and the ninth bit of x. */
  high = x < 0 ? 3 : 2;
  objects.bytes[512 + (k >> 2)] |= high << 2 * (k & 3);
}

/* The two tile columns of a column of blocks. */
static void draw_column(uint8_t column) {
  static const uint8_t tile[] = {0, 2, 4, 6, 8, 10, 12};
  uint8_t row;
  for (row = 0; row < ROWS; row++) {
    uint8_t t = tile[blocks[row][column]];
    strip[0][2 * row] = t;
    strip[1][2 * row] = t + 1;
    strip[0][2 * row + 1] = t + 16;
    strip[1][2 * row + 1] = t + 17;
  }
  strip_to = FRONT + 2 * (BAR / 8) * 16 + (column & 15) * 2;
  if (column & 16)
    strip_to += 0x400;
  strip_ready = 1;
}

/* Waits for the next picture with all that is in the tables. */
static void show(void) {
  uint8_t k;
  for (k = used; k < 128; k++)
    objects.at[k].y = 240;
  ready = 1;
  snes_wait();
  used = 0;
  memset(objects.bytes + 512, 0, 32);
}

/* ---- The rules ---- */

enum { AIR, GROUND, EARTH, BRICKS, THORNS, DOOR_TOP, DOOR };

static uint8_t block_at(int16_t x, int16_t y) {
  if (y < BAR || x < 0 || x >= 16 * COLUMNS)
    return AIR;
  return blocks[(uint8_t)(y - BAR) >> 4][(uint16_t)x >> 4];
}

static uint8_t solid(int16_t x, int16_t y) {
  uint8_t b = block_at(x, y);
  return b >= GROUND && b <= BRICKS;
}

static void begin_level(void) {
  uint8_t row, column;
  struct thing *t = things;
  count = lights = caught = 0;
  for (row = 0; row < ROWS; row++)
    for (column = 0; column < COLUMNS; column++) {
      uint8_t b = AIR;
      switch (level[row][column]) {
      case 'g': b = GROUND; break;
      case 'e': b = EARTH; break;
      case '=': b = BRICKS; break;
      case '^': b = THORNS; break;
      case 'D': b = DOOR_TOP; break;
      case 'd': b = DOOR; break;
      case '<':
        fox.x = column << 8;
        fox.y = (row << 8) + (BAR << 4);
        break;
      case '*':
      case 'm':
        t->x = column << 4;
        t->y = (row << 4) + BAR;
        t->kind = level[row][column] == '*' ? FIREFLY : BEETLE;
        t->dx = -1;
        lights += t->kind == FIREFLY;
        t++;
        count++;
        break;
      }
      blocks[row][column] = b;
    }
  fox.dx = fox.dy = 0;
  fox.on_ground = fox.left = fox.step = 0;
  fox.safe = 0;
}

static void bar(void) {
  snes_at(1, 1);
  printf("LIGHTS %2u/%u  LIVES %u  TIME %3u", caught, lights, lives, seconds);
}

/* The camera follows, and the front layer grows on the side it goes to. */
static void look(void) {
  int16_t to = (fox.x >> 4) - 120;
  uint8_t before = camera >> 4, now;
  if (to < 0)
    to = 0;
  if (to > 16 * COLUMNS - 256)
    to = 16 * COLUMNS - 256;
  camera = to;
  now = camera >> 4;
  if (now > before && now + 16 < COLUMNS)
    draw_column(now + 16);
  else if (now < before)
    draw_column(now);
}

static void move_fox(void) {
  uint16_t pad = snes_pad[0];
  int16_t x, y;
  if (pad & PAD_LEFT) {
    if (fox.dx > -28) fox.dx -= 2;
    fox.left = 1;
  } else if (pad & PAD_RIGHT) {
    if (fox.dx < 28) fox.dx += 2;
    fox.left = 0;
  } else if (fox.dx) {
    fox.dx += fox.dx > 0 ? -1 : 1;
  }
  if (snes_pressed[0] & PAD_B && fox.on_ground) {
    fox.dy = -76;
    snes_sound(JUMP, 40, 40);
  }
  /* Higher as long as B is down. */
  fox.dy += fox.dy < 0 && pad & PAD_B ? 3 : 6;
  if (fox.dy > 80)
    fox.dy = 80;

  /* Sideways: the fox is 12 dots wide, from 2 to 13. */
  fox.x += fox.dx;
  if (fox.x < 0)
    fox.x = 0;
  if (fox.x > 16 * (16 * COLUMNS - 16))
    fox.x = 16 * (16 * COLUMNS - 16);
  x = fox.x >> 4;
  y = fox.y >> 4;
  if (fox.dx > 0 && (solid(x + 13, y + 2) || solid(x + 13, y + 14))) {
    fox.x = (((x + 13) & ~15) - 14) << 4;
    fox.dx = 0;
  } else if (fox.dx < 0 && (solid(x + 2, y + 2) || solid(x + 2, y + 14))) {
    fox.x = (((x + 2) & ~15) + 14) << 4;
    fox.dx = 0;
  }
  x = fox.x >> 4;

  /* Up and down. */
  fox.y += fox.dy;
  y = fox.y >> 4;
  fox.on_ground = 0;
  if (fox.dy >= 0) {
    if (solid(x + 4, y + 16) || solid(x + 11, y + 16)) {
      fox.y = (y & ~15) << 4;
      fox.dy = 0;
      fox.on_ground = 1;
    }
  } else if (solid(x + 4, y) || solid(x + 11, y)) {
    fox.y = ((y & ~15) + 16) << 4;
    fox.dy = 0;
  }
  if (fox.dx)
    fox.step++;
}

/* Moves and draws all others; 1: the fox is hurt. */
static uint8_t move_things(void) {
  struct thing *t = things;
  uint8_t k, hurt = 0, beat = snes_frames >> 3 & 1;
  int16_t x = fox.x >> 4;
  uint8_t y = fox.y >> 4;
  for (k = 0; k < count; k++, t++) {
    int16_t on_screen = t->x - camera, away;
    uint8_t below;
    /* What is far away sleeps. */
    if (!t->kind || (uint16_t)(on_screen + 32) >= 320)
      continue;
    if (t->kind == BEETLE && snes_frames & 1) {
      int16_t front = t->dx < 0 ? t->x : t->x + 15;
      if (solid(front, t->y + 8) || !solid(front, t->y + 16))
        t->dx = -t->dx;
      else
        t->x += t->dx;
    }
    away = t->x - x;
    below = t->y - y + 12;
    if (away > -11 && away < 11 && below < 24) {
      if (t->kind == FIREFLY) {
        t->kind = 0;
        caught++;
        snes_sound(LIGHT, 50, 50);
        bar();
        continue;
      }
      if (fox.dy > 0 && below > 14) {
        t->kind = 0;
        fox.dy = -60;
        snes_sound(LIGHT, 20, 20);
        continue;
      }
      hurt = 1;
    }
    if (t->kind == FIREFLY)
      object(on_screen, t->y, beat ? 8 : 10, 0x20);
    else
      object(on_screen, t->y, beat ? 12 : 14, t->dx > 0 ? 0x60 : 0x20);
  }
  return hurt;
}

static void draw_fox(void) {
  uint8_t tile = !fox.on_ground ? 6 : fox.dx ? 2 + (fox.step >> 2 & 2) : 0;
  /* Just hurt: it blinks. */
  if (fox.safe & 4)
    return;
  object((fox.x >> 4) - camera, (fox.y >> 4) - 1, tile, fox.left ? 0x20 : 0x60);
}

/* The whole screen anew, dark meanwhile. */
static void begin_place(void) {
  uint8_t k;
  INIDISP = 0x80;
  camera = 0;
  for (k = 0; k < 17; k++) {
    draw_column(k);
    show();
  }
  INIDISP = 0x0f;
}

static void say(const char *what, const char *more) {
  snes_at(1, 0);
  printf("%-31s", what);
  snes_at(1, 1);
  printf("%-31s", more);
}

/* 1: all the way to the door. */
static uint8_t play(void) {
  uint8_t ticks = 0;
  lives = 3;
  seconds = 0;
  begin_level();
  begin_place();
  say("", "");
  bar();
  for (;;) {
    uint8_t hurt;
    move_fox();
    look();
    draw_fox();
    hurt = move_things();
    if (block_at((fox.x >> 4) + 8, (fox.y >> 4) + 12) == THORNS)
      hurt = 1;
    if (fox.safe) {
      fox.safe--;
    } else if (hurt) {
      snes_sound(OUCH, 60, 60);
      lives--;
      bar();
      if (!lives)
        return 0;
      fox.safe = 120;
      fox.dy = -64;
    }
    if (block_at((fox.x >> 4) + 8, (fox.y >> 4) + 8) >= DOOR_TOP)
      return 1;
    if (++ticks == 60) {
      ticks = 0;
      seconds++;
      bar();
    }
    show();
  }
}

int main(void) {
  static char line[32];
  BGMODE = 0x09; /* mode 1, the third layer in front */
  BG1SC = FRONT >> 8 | 1;
  BG2SC = BACK >> 8;
  BG3SC = TEXT >> 8;
  BG12NBA = BLOCKS >> 12 | HILLS >> 12 << 4;
  BG34NBA = LETTERS >> 12;
  OBSEL = WHO >> 13;
  BG1VOFS = BG2VOFS = BG3VOFS = 0xff;
  BG1VOFS = BG2VOFS = BG3VOFS = 0xff;
  snes_to_vram(BLOCKS, block_tiles, sizeof block_tiles);
  snes_to_vram(HILLS, hill_tiles, sizeof hill_tiles);
  snes_to_vram(BACK, hill_map, sizeof hill_map);
  snes_to_vram(WHO, who_tiles, sizeof who_tiles);
  snes_to_cgram(0, block_palette, sizeof block_palette);
  snes_to_cgram(16, hill_palette, sizeof hill_palette);
  snes_to_cgram(128, who_palette, sizeof who_palette);
  /* The text takes palette 7 of the third layer. */
  CGADD = 29;
  CGDATA = (uint8_t)SNES_RGB(31, 30, 24);
  CGDATA = SNES_RGB(31, 30, 24) >> 8;
  snes_text(TEXT, LETTERS, 0x2000 | 7 << 10);
  snes_sounds(sounds, sizeof sounds);
  snes_music(tune);

  layers = 0x13;
  snes_on_vblank(on_vblank);
  snes_on_line(BAR, below_the_bar);
  begin_level();
  begin_place();
  say("FIREFLIES", "Press Start");
  for (;;) {
    while (!(snes_pressed[0] & PAD_START)) {
      draw_fox();
      show();
    }
    if (play()) {
      snprintf(line, sizeof line, "HOME! %u of %u in %u seconds", caught, lights, seconds);
      say(line, "Start: once more");
    } else {
      say("THE BEETLES HAVE WON", "Start: once more");
    }
  }
}
