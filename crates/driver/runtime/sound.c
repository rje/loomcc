/* Sounds and music (<snesio.h>'s snes_sounds, snes_sound, snes_music).

   The sound CPU only has the little program below. It takes from the ports
   what the main CPU tells it: three bytes for its memory, or two for the sound
   chip's registers. The music is played here, in snes_wait(). So the song
   stays in ROM, and the sounds have the sound CPU's memory for themselves. */
#include <snesio.h>

/* At $0200 of its memory. A new number in port 0 says that the other three are
   there; the program answers with the same number.

     start:   mov x,$f4
     next:    cmp x,$f4      beq next       mov x,$f4      bmi data
              mov a,$f5      bmi address
              mov $f2,a      mov $f3,$f6    inc a          mov $f2,a
              mov $f3,$f7    mov $f4,x      bra next
     address: movw ya,$f6    movw $00,ya    mov $f4,x      bra next
     data:    mov y,#0       mov a,$f5      mov [$00]+y,a  inc y
              mov a,$f6      mov [$00]+y,a  inc y
              mov a,$f7      mov [$00]+y,a  mov $f4,x
              mov a,#3       mov y,#0       addw ya,$00    movw $00,ya
              bra next */
static const uint8_t program[] = {
  0xf8, 0xf4,
  0x3e, 0xf4, 0xf0, 0xfc, 0xf8, 0xf4, 0x30, 0x1b,
  0xe4, 0xf5, 0x30, 0x0f,
  0xc4, 0xf2, 0xfa, 0xf6, 0xf3, 0xbc, 0xc4, 0xf2,
  0xfa, 0xf7, 0xf3, 0xd8, 0xf4, 0x2f, 0xe5,
  0xba, 0xf6, 0xda, 0x00, 0xd8, 0xf4, 0x2f, 0xdd,
  0x8d, 0x00, 0xe4, 0xf5, 0xd7, 0x00, 0xfc,
  0xe4, 0xf6, 0xd7, 0x00, 0xfc,
  0xe4, 0xf7, 0xd7, 0x00, 0xd8, 0xf4,
  0xe8, 0x03, 0x8d, 0x00, 0x7a, 0x00, 0xda, 0x00,
  0x2f, 0xc1,
};
#define PROGRAM 0x0200
/* Where the chip finds each sound: its start, and where it goes on. */
#define DIRECTORY 0x0300
#define SAMPLES 0x0400
#define SAMPLES_END 0xfc00
/* The last eight are for sounds that music starts in the middle. */
#define SOUNDS 56

/* The chip's registers; those of a voice, + 16 * voice. */
#define VOLUME 0x00
#define PITCH 0x02
#define SOURCE 0x04
#define GAIN 0x06
#define MAIN_LEFT 0x0c
#define MAIN_RIGHT 0x1c
#define ECHO_LEFT 0x2c
#define ECHO_RIGHT 0x3c
#define START 0x4c
#define STOP 0x5c
#define FLAGS 0x6c

static struct sound {
  uint16_t start, end, again, pitch;
} sounds[SOUNDS];
static uint8_t running, count;
/* The voice of the last snes_sound. */
static uint8_t voice;

/* A voice of the music. */
static struct channel {
  uint16_t period, target, tuning;
  /* What the chip has been told: a period, and a volume with a side. */
  uint16_t told, told_level;
  uint8_t sound, volume, side;
  uint8_t effect, with;
  uint8_t speed, vibrato, vibrato_at, tremolo, tremolo_at, offset;
  uint8_t row, times;
  /* A note that waits for a tick. */
  uint8_t waits;
  /* snes_sound has the voice until the next note. */
  uint8_t lent;
} channels[8];
static const uint8_t *song;
static uint8_t voices, order, row, speed, tempo, tick;
/* The next byte of the pattern; how far to the next tick; the last frame. */
static uint16_t at, part, frame;
/* How often the row stays, and whether this is such a time. */
static uint8_t repeats, stays;
static uint8_t jump, jump_order, jump_row;
static uint8_t pal;
uint8_t snes_music_volume;
static uint8_t told_volume;
/* No volume. */
#define UNTOLD 0xff
/* snes_wait() calls it (start.asm). */
extern void (*lcc_music)(void);

static void ready(uint8_t number) {
  APUIO0 = number;
  while (APUIO0 != number) ;
}

static void address(uint16_t a) {
  APUIO1 = 0x80;
  APUIO2 = a;
  APUIO3 = a >> 8;
  ready((count = (count + 1) & 0x7f));
}

/* Two registers next to each other. */
static void set(uint8_t reg, uint16_t values) {
  APUIO1 = reg;
  APUIO2 = values;
  APUIO3 = values >> 8;
  ready((count = (count + 1) & 0x7f));
}

static void data(const uint8_t *from, uint16_t bytes) {
  uint16_t k;
  uint8_t number = count;
  for (k = 0; k < bytes; k += 3) {
    APUIO1 = from[k];
    APUIO2 = from[k + 1];
    APUIO3 = from[k + 2];
    number = (number + 1) | 0x80;
    ready(number);
  }
  count = number & 0x7f;
}

/* Where the chip finds a sound. */
static void entry(uint8_t n, uint16_t start, uint16_t again) {
  uint8_t e[6];
  e[0] = start;
  e[1] = start >> 8;
  e[2] = again;
  e[3] = again >> 8;
  address(DIRECTORY + 4 * n);
  data(e, 4);
}

/* The program goes there the way the sound CPU knows from the factory. */
static void begin(void) {
  uint8_t k;
  while (APUIO0 != 0xaa || APUIO1 != 0xbb) ;
  APUIO1 = 1;
  APUIO2 = (uint8_t)PROGRAM;
  APUIO3 = PROGRAM >> 8;
  ready(0xcc);
  for (k = 0; k < sizeof program; k++) {
    APUIO1 = program[k];
    ready(k);
  }
  APUIO1 = 0;
  APUIO2 = (uint8_t)PROGRAM;
  APUIO3 = PROGRAM >> 8;
  count = sizeof program + 1;
  ready(count);
  running = 1;
}

static void stop(uint8_t which) {
  /* (With each of these two goes the register after it.) */
  set(STOP, which | (uint16_t)(DIRECTORY >> 8) << 8);
}

static void start(uint8_t which) {
  stop(0);
  set(START, which);
}

/* Where the next sound goes, how much of this one is missing, and what has
   come of the six bytes in front of the next. */
static uint16_t to, missing;
static uint8_t head[6], heads, sound;

void snes_sounds(const void *file, uint16_t bytes) {
  struct sound *s = sounds;
  uint8_t n;
  lcc_music = 0;
  voices = 0;
  voice = 0;
  if (!running)
    begin();
  /* All is as at power-on, and nothing is heard. */
  set(FLAGS, 0xe0);
  for (n = 0; n < SOUNDS; n++, s++)
    s->pitch = 0;
  to = SAMPLES;
  missing = heads = sound = 0;
  snes_more_sounds(file, bytes);
  stop(0);
  set(START, 0);
  set(MAIN_LEFT, 0x7f);
  set(MAIN_RIGHT, 0x7f);
  /* These also turn off that one voice bends another, and noise. */
  set(ECHO_LEFT, 0);
  set(ECHO_RIGHT, 0);
  set(FLAGS, 0x20);
}

void snes_more_sounds(const void *file, uint16_t bytes) {
  const uint8_t *from = file;
  while (bytes) {
    uint16_t length;
    struct sound *s;
    if (missing) {
      length = missing < bytes ? missing : bytes;
      if (length <= SAMPLES_END - to) {
        address(to);
        data(from, length);
        to += length;
      }
      from += length;
      bytes -= length;
      missing -= length;
      continue;
    }
    head[heads++] = *from++;
    bytes--;
    if (heads < 6)
      continue;
    heads = 0;
    if (sound == SOUNDS)
      return;
    s = &sounds[sound];
    missing = head[0] | head[1] << 8;
    if (missing <= SAMPLES_END - to)
      s->pitch = head[2] | head[3] << 8;
    s->start = to;
    s->end = to + missing;
    s->again = to;
    if (head[5] != 0xff)
      s->again += head[4] | head[5] << 8;
    entry(sound++, s->start, s->again);
  }
}

static uint8_t bit(uint8_t v) {
  static const uint8_t bits[8] = {1, 2, 4, 8, 16, 32, 64, 128};
  return bits[v];
}

/* The sound that a voice plays, from its beginning; as loud as it is. */
static void source(uint8_t v, uint8_t sound) {
  set(16 * v + SOURCE, sound);
  set(16 * v + GAIN, 0x7f00);
}

uint8_t snes_sound(uint8_t number, uint8_t left, uint8_t right) {
  uint8_t v = voice;
  number--;
  if (number >= SOUNDS || !sounds[number].pitch)
    return 8;
  if (v <= voices || v == 0)
    v = 8;
  voice = --v;
  if (v < voices) {
    channels[v].lent = 1;
    channels[v].told = 0;
    channels[v].told_level = UNTOLD;
  }
  set(16 * v + VOLUME, left | right << 8);
  set(16 * v + PITCH, sounds[number].pitch);
  source(v, number);
  start(bit(v));
  return v;
}

void snes_sound_stop(uint8_t v) {
  if (v < 8)
    stop(bit(v));
}

/* Where a song keeps what (crates/sound/src/module.rs). */
#define PITCHES 4
#define SETTINGS (PITCHES + 1024)
#define PLACES (SETTINGS + 4 * 31)
#define word(a) (*(const uint16_t *)(song + (a)))

static uint16_t scale(uint16_t v, uint16_t by) {
  return (uint32_t)v * by >> 15;
}

static uint16_t pitch_of(uint16_t period) {
  uint8_t down = 4;
  uint16_t pitch;
  while (period >= 1024) {
    period >>= 1;
    down++;
  }
  while (period < 512) {
    period <<= 1;
    if (!down--)
      return 0x3fff;
  }
  pitch = word(PITCHES - 1024 + 2 * period);
  return pitch >> down;
}

/* A quarter of a wave twice: 255 at the top. */
static const uint8_t wave[32] = {
  0, 24, 49, 74, 97, 120, 141, 161, 180, 197, 212, 224, 235, 244, 250, 253,
  255, 253, 250, 244, 235, 224, 212, 197, 180, 161, 141, 120, 97, 74, 49, 24,
};

/* How far a wave is off at this place, moved on; `with`: speed and depth. */
static uint8_t swing(uint8_t *place, uint8_t with) {
  uint8_t p = *place, d = (uint16_t)(wave[p & 31] * (uint16_t)(with & 15)) >> 7;
  *place = (p + (with >> 4)) & 63;
  return d;
}

/* Tells the chip how high and how loud a channel is now. */
static void tell(struct channel *c, uint8_t v, uint16_t period, uint8_t volume) {
  uint16_t level = volume | c->side << 8, both;
  if (c->lent)
    return;
  if (period && period != c->told) {
    c->told = period;
    set(v + PITCH, pitch_of(period));
  }
  if (level != c->told_level) {
    c->told_level = level;
    volume = (uint16_t)(volume * (uint16_t)told_volume) >> 6;
    both = (uint16_t)(volume * (uint16_t)c->side) & 0xff00;
    both |= (uint16_t)(volume * (uint16_t)(uint8_t)~c->side) >> 8;
    set(v + VOLUME, both);
  }
}

/* The slides that volumes and periods have. */
static void slide_volume(struct channel *c, uint8_t up, uint8_t down) {
  int16_t v = c->volume;
  v += up;
  v -= down;
  c->volume = v < 0 ? 0 : v > 64 ? 64 : v;
}

static void slide_period(struct channel *c, int16_t by) {
  int16_t p = c->period + by;
  if (c->period)
    c->period = p < 28 ? 28 : p > 2047 ? 2047 : p;
}

/* A note begins. The voices to start. */
static uint8_t note(struct channel *c, uint8_t n) {
  uint8_t s = c->sound;
  if (!s || !sounds[s - 1].pitch) {
    /* A sound that is not there. */
    c->volume = 0;
    return 0;
  }
  s--;
  c->lent = 0;
  if (c->effect == 9 && c->offset) {
    /* 256 samples are 144 bytes. */
    uint16_t from = sounds[s].start + (uint16_t)(144 * (uint16_t)c->offset);
    if (from >= sounds[s].end || from < sounds[s].start) {
      c->volume = 0;
    } else {
      entry(SOUNDS + n, from, sounds[s].again);
      s = SOUNDS + n;
    }
  }
  source(n, s);
  c->vibrato_at = c->tremolo_at = 0;
  return bit(n);
}

/* What the pattern says: past one row of it. */
static void skip(void) {
  uint8_t mask = song[at++];
  for (; mask; mask >>= 1)
    if (mask & 1) {
      uint8_t what = song[at++];
      if (what & 0x20)
        at += 2;
      if (what & 0x40)
        at += 2;
    }
}

static void go_to(uint8_t o, uint8_t r) {
  if (o >= song[1])
    o = song[2];
  order = o;
  row = r;
  at = word(PLACES + 2 * o);
  while (r--)
    skip();
}

/* The first tick of a row. */
static uint8_t new_row(void) {
  struct channel *c = channels;
  uint8_t mask = song[at++], n, starts = 0;
  for (n = 0; n < voices; n++, c++, mask >>= 1) {
    uint16_t period = 0;
    uint8_t what, high, low;
    c->effect = c->with = 0;
    c->waits = 0;
    if (!(mask & 1))
      continue;
    what = song[at++];
    if (what & 0x20) {
      period = word(at);
      at += 2;
    }
    if (what & 0x40) {
      c->effect = song[at];
      c->with = song[at + 1];
      at += 2;
    }
    what &= 31;
    if (what) {
      uint16_t setting = SETTINGS - 4 + 4 * what;
      c->sound = what;
      c->tuning = word(setting);
      c->volume = song[setting + 2];
    }
    high = c->with >> 4;
    low = c->with & 15;
    if (c->effect == 14 && high == 5) {
      /* Eighths of a semitone, 8 to 15 for -8 to -1; each is 1/139 of the
         period. */
      c->tuning = 32768u - 236 * (low < 8 ? (int16_t)low : (int16_t)low - 16);
    }
    if (period) {
      period = scale(period, c->tuning);
      if ((c->effect == 3 || c->effect == 5) && c->period) {
        c->target = period;
      } else {
        c->period = period;
        if (c->effect == 9 && c->with)
          c->offset = c->with;
        if (c->effect == 14 && high == 13 && low)
          c->waits = low;
        else
          starts |= note(c, n);
      }
    }
    switch (c->effect) {
    case 3:
      if (c->with)
        c->speed = c->with;
      break;
    case 4:
      if (low)
        c->vibrato = (c->vibrato & 0xf0) | low;
      if (high)
        c->vibrato = (c->vibrato & 15) | high << 4;
      break;
    case 7:
      if (low)
        c->tremolo = (c->tremolo & 0xf0) | low;
      if (high)
        c->tremolo = (c->tremolo & 15) | high << 4;
      break;
    case 8:
      c->side = c->with;
      break;
    case 11:
      jump_order = c->with;
      jump_row = 0;
      jump = 1;
      break;
    case 12:
      c->volume = c->with > 64 ? 64 : c->with;
      break;
    case 13:
      if (!jump)
        jump_order = order + 1;
      jump_row = 10 * high + low;
      if (jump_row > 63)
        jump_row = 0;
      jump = 1;
      break;
    case 14:
      switch (high) {
      case 1: slide_period(c, -(int16_t)low); break;
      case 2: slide_period(c, low); break;
      case 9:
        if (low && !period)
          starts |= note(c, n);
        break;
      case 6:
        if (!low) {
          c->row = row;
        } else if (c->times ? --c->times : (c->times = low)) {
          jump_order = order;
          jump_row = c->row;
          jump = 1;
        }
        break;
      case 8: c->side = low * 17; break;
      case 10: slide_volume(c, low, 0); break;
      case 11: slide_volume(c, 0, low); break;
      case 12:
        if (!low)
          c->volume = 0;
        break;
      case 14: repeats = low; break;
      }
      break;
    case 15:
      if (c->with >= 32)
        tempo = c->with;
      else if (c->with)
        speed = c->with;
      break;
    }
  }
  return starts;
}

/* The other ticks. The voices to start. */
static uint8_t go_on(struct channel *c, uint8_t n) {
  uint8_t high = c->with >> 4, low = c->with & 15;
  switch (c->effect) {
  case 1: slide_period(c, -(int16_t)c->with); break;
  case 2: slide_period(c, c->with); break;
  case 5:
    slide_volume(c, high, high ? 0 : low);
    /* and */
  case 3:
    if (c->target && c->period) {
      if (c->period < c->target) {
        c->period += c->speed;
        if (c->period < c->target)
          break;
      } else {
        slide_period(c, -(int16_t)c->speed);
        if (c->period > c->target)
          break;
      }
      /* There. */
      c->period = c->target;
      c->target = 0;
    }
    break;
  case 6:
  case 10: slide_volume(c, high, high ? 0 : low); break;
  case 14:
    if (high == 9 && low && tick % low == 0)
      return note(c, n);
    if (high == 12 && tick == low)
      c->volume = 0;
    if (high == 13 && tick == c->waits)
      return note(c, n);
    break;
  }
  return 0;
}

static void one_tick(void) {
  /* 32768 for each semitone less. */
  static const uint16_t semitones[16] = {
    32768, 30929, 29193, 27554, 26008, 24548, 23170, 21870, 20643, 19484, 18390, 17358, 16384, 15464, 14596, 13777,
  };
  struct channel *c;
  uint8_t starts = 0, n;
  if (tick == 0) {
    if (!stays)
      starts = new_row();
  } else {
    for (c = channels, n = 0; n < voices; n++, c++)
      if (c->effect)
        starts |= go_on(c, n);
  }
  if (snes_music_volume != told_volume) {
    told_volume = snes_music_volume;
    for (c = channels, n = 0; n < voices; n++, c++)
      c->told_level = UNTOLD;
  }
  for (c = channels, n = 0; n < voices; n++, c++) {
    uint16_t period = c->period;
    uint8_t volume = c->volume;
    if (c->waits > tick)
      period = 0; /* the last one still */
    if (c->effect == 0 && c->with && period) {
      uint8_t third = tick % 3;
      if (third)
        period = scale(period, semitones[third == 1 ? c->with >> 4 : c->with & 15]);
    } else if ((c->effect == 4 || c->effect == 6) && tick && period) {
      uint8_t down = c->vibrato_at & 32, by = swing(&c->vibrato_at, c->vibrato);
      period = down ? period - by : period + by;
    } else if (c->effect == 7 && tick) {
      uint8_t down = c->tremolo_at & 32, by = swing(&c->tremolo_at, c->tremolo) << 1;
      int16_t v = down ? volume - by : volume + by;
      volume = v < 0 ? 0 : v > 64 ? 64 : v;
    }
    tell(c, n << 4, period, volume);
  }
  if (starts)
    start(starts);
  if (++tick < speed)
    return;
  tick = 0;
  stays = 0;
  if (repeats) {
    repeats--;
    stays = 1;
  } else if (jump) {
    jump = 0;
    go_to(jump_order, jump_row);
  } else if (++row == 64) {
    go_to(order + 1, 0);
  }
}

static void play(void) {
  uint8_t passed = snes_frames - frame;
  frame += passed;
  /* A program that takes two frames for a picture has the same music. */
  if (passed > 4)
    passed = 4;
  while (passed--) {
    /* Two ticks in a second for five beats in a minute; 16384 are one. */
    part += tempo * (uint16_t)(pal ? 131 : 109);
    while (part >= 16384) {
      part -= 16384;
      one_tick();
    }
  }
}

void snes_music(const void *file) {
  struct channel *c;
  uint8_t n;
  lcc_music = 0;
  for (n = 0; n < voices; n++)
    if (!channels[n].lent)
      stop(bit(n));
  voices = 0;
  if (!file || !running)
    return;
  song = file;
  for (n = 0, c = channels; n < 8; n++, c++) {
    static const struct channel none = {.told_level = UNTOLD};
    *c = none;
    /* 0 is the left; as on the Amiga, but not all the way. */
    c->side = (n + 1) & 2 ? 192 : 64;
  }
  voices = song[0];
  speed = 6;
  tempo = 125;
  tick = repeats = stays = jump = 0;
  snes_music_volume = 64;
  part = 0;
  frame = snes_frames;
  pal = STAT78 & 0x10;
  go_to(0, 0);
  lcc_music = play;
}
