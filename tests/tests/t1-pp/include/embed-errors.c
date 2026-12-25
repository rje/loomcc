// loomcc-do: preprocess
int a[] = {
#embed "no-such.bin" // loomcc-error
#embed "angle.h" colour(3) // loomcc-error
#embed // loomcc-error
#embed "angle.h" limit(-1) // loomcc-error
#embed "angle.h" limit(1 // loomcc-error
#embed <x // loomcc-error
};
