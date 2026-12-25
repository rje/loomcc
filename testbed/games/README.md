# Games as test targets

Six small games for PVSnesLib, written for this repository (MIT, art included).
Each is built with 816-tcc and with loomcc and played by a script. After every
tick the game's variables and its sprites must be the same in both builds, and
the same as in a third build for the host, which says who is right if they are
not. The pictures of every fifth tick are compared too.

| game | cartridge | what its code is like |
|---|---|---|
| `mossrun` | LoROM | platformer: actors with function pointers, tile collisions, scrolling |
| `emberline` | LoROM, FastROM | shooter: many small objects, a stage script in bytecode, an NMI handler in C, bit-fields |
| `gemfall` | HiROM | puzzle duel: boards passed and returned by value, recursion, a computer player |
| `lanternhold` | LoROM, 8 KB battery RAM | role-playing game: tables of structures and strings, talk scripts, 32-bit sums, saving and loading |
| `dustlap` | LoROM | racing game in mode 7: 24.8 numbers, rotation, 32-bit products and quotients |
| `siegegrid` | LoROM | tactics: a heap, a general sort with a comparison function, minimax, unions, assembly that C calls and that calls C |

```sh
export PVSNESLIB_HOME=...                 # 4.8.0, see testbed/pvsneslib/build.sh
cargo build --release --workspace
testbed/games/play.py                     # all; about three minutes on four cores
testbed/games/play.py dustlap --ticks 500
testbed/games/play.py --link              # loomcc links its ROMs, without WLA-DX
testbed/games/play.py mossrun --work /tmp/x --shots 100    # keeps ROMs and pictures
```

A game is an ordinary project: `make` in its folder builds it with 816-tcc,
`make RULES=.../pvsneslib/loomcc_rules` with loomcc.

## The clock

The builds need different numbers of frames for the same work, so frames cannot
be compared. Each game counts its ticks in `game_tick`, as the last thing it
does in one. `loomcc-emu ticks` holds the buttons of the script by that clock
and reports the state and the picture that belong to each tick. A tick's
picture is the frame after the first vertical blanking that finds the game
waiting.

The table that `play.py` prints has, for both builds, the mean number of clocks
in a tick and that of the worst hundredth, in thousands (a frame has 357), and
how many ticks came late, that is, took more than one frame.

## Files

- `kit/`: text, sprites, copies in vertical blanking, random numbers; shared.
  `kit/art.py` makes tiles, sprites and palettes from a game's `art.txt`.
- `GAME/game.json`: the variables to watch and the plays. A play is a list of
  steps: `"30"` waits, `"4 a+right"` holds buttons for four ticks,
  `"monkey TICKS SEED a*3 ..."` presses at random, `"tape NAME"` replays one.
- `GAME/NAME.tape`: written by `record.py GAME NAME`, which looks for good play:
  it tries many ways to go on and keeps the best by the goal in `game.json`.
- `GAME/expected.json`: hashes from the host build, so that `play.py` needs no
  clang and lli. After a change to a game: `play.py GAME --update`.
- `host/`: PVSnesLib for the host build, as far as the games use it.

## What to watch when writing one

- 816-tcc has to compile it. Where it gets something wrong
  ([TCC-BUGS](../../tests/docs/TCC-BUGS.md)), the game is written another way,
  with a comment.
- In watched variables: no pointers, and `u32` members at multiples of four, so
  that all three compilers lay them out alike.
- Copies to video memory must end within vertical blanking in the slower build
  too; `play.py` reports it if they do not.

The games cover much ordinary code, not the corners: with a compiler that
forgets to mask bytes all fail within a few ticks, but one that loses the 17th
bit in a division passes. `tests/` has those cases.
