// loomcc-do: syntax
// Pictures: what is wrong with a file or with what is asked of it.
#embed "../../../../examples/picture/bird.png" loomcc::tiles // loomcc-error
#embed "../../../../examples/picture/bird.png" loomcc::tiles(5) // loomcc-error
#embed "../../../../examples/picture/bird.png" loomcc::palette(4, 1) // loomcc-error
#embed "../../../../examples/picture/bird.png" loomcc::map(4, 1, 9) // loomcc-error
#embed "embed-pictures.c" loomcc::tiles(4) // loomcc-error
