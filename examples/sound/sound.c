/* Music and sounds without PVSnesLib:

     loomcc --standalone sound.c -o sound.sfc

   A plays a sound, L and R make the music softer and louder, Start stops it
   or begins it again. */
#include <snesio.h>
#include <stdio.h>

static const uint8_t sounds[] = {
#embed "tune.mod" loomcc::sounds
  ,
#embed "jump.wav" loomcc::sounds
};
static const uint8_t tune[] = {
#embed "tune.mod" loomcc::song
};
#define JUMP 32

int main(void) {
  uint8_t playing = 1;
  snes_console();
  puts("Music from a MOD file.\n\nA: a sound\nL, R: softer, louder\nStart: off, on");
  snes_sounds(sounds, sizeof sounds);
  snes_music(tune);
  for (;;) {
    snes_wait();
    if (snes_pressed[0] & PAD_A)
      snes_sound(JUMP, 60, 60);
    if ((snes_pad[0] & PAD_L) && snes_music_volume)
      snes_music_volume--;
    if ((snes_pad[0] & PAD_R) && snes_music_volume < 64)
      snes_music_volume++;
    if (snes_pressed[0] & PAD_START) {
      playing = !playing;
      snes_music(playing ? tune : 0);
    }
  }
}
