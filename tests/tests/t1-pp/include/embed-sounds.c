// Sounds from WAV files and songs from MOD files.
// loomcc-do: compile
const unsigned char jump[] = {
#embed "../../../../examples/sound/jump.wav" loomcc::sounds
};
const unsigned char sounds[] = {
#embed "../../../../examples/sound/tune.mod" loomcc::sounds
};
const unsigned char song[] = {
#embed "../../../../examples/sound/tune.mod" loomcc::song
};
// 4000 samples of 16,000 in a second.
_Static_assert(sizeof jump == 6 + 4000 / 16 * 9, "");
_Static_assert(sizeof sounds > 31 * 6 + 256, "");
_Static_assert(sizeof song > 1408, "");
const unsigned char bad[] = {
#embed "../../../../examples/sound/jump.wav" loomcc::song // loomcc-error
};
