# loomcc results

(`docs/results/<phase>.json` are the benchmark summaries behind the
progress table; `docs/results/m8/` holds the Cliffside build's records.)

All numbers come from `testbed/harness` (see testbed/bench/README.md): one ROM per
benchmark and variant, the unit under test called through the 816-tcc ABI by an
816-tcc-compiled driver, run in loom-emulator (MesenCore).

- **bytes**: the unit's code + read-only data (hand asm: its sections; loomcc: every
  section it emitted, including its helpers).
- **instr**: instructions executed inside the unit's labels (and helpers it calls)
  during `bench_run`, from `loom-emulator trace --profile`.
- **clocks**: master clocks between the two H/V-counter latches around `bench_run`,
  minus the harness's own 480-clock overhead. They include the driver's 816-tcc call
  sequences (argument pushes, `jsl`, pops), which every variant pays alike, so the
  clock ratios understate the differences inside the units.
- **equal**: host (clang), tcc, asm and loomcc produced the same result words.
- **cstack bytes**: WRAM loomcc reserves for static frames (the compiled stack).

Variants: **tcc** = 816-tcc 0.9.25 + 816-opt (Loom's pipeline), **asm** = the hand-written
assembly that replaced the C in Loom's history, **loomcc** = this compiler.

## Six games (testbed/games)

Whole games, played by a script; see [testbed/games/README.md](../testbed/games/README.md).
Variables, sprites and pictures are the same in both builds. Clocks in thousands
for a tick, waiting not counted; a frame has 357. Late: ticks that took more than one frame.

| play | ticks | 816-tcc: mean | worst 1% | late | loomcc: mean | worst 1% | late | mean, loomcc/tcc |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| dustlap race | 3038 | 2428 | 3480 | 3030 | 472 | 634 | 2805 | 0.19 |
| dustlap crash | 1518 | 2082 | 2624 | 1512 | 420 | 558 | 1322 | 0.20 |
| emberline win | 4827 | 364 | 904 | 2261 | 140 | 279 | 0 | 0.38 |
| emberline fight | 1258 | 368 | 829 | 496 | 143 | 277 | 0 | 0.39 |
| gemfall duel | 2635 | 564 | 2377 | 2237 | 165 | 860 | 314 | 0.29 |
| gemfall lose | 1371 | 420 | 2635 | 480 | 109 | 890 | 90 | 0.26 |
| lanternhold quest | 4908 | 70 | 1122 | 95 | 29 | 288 | 25 | 0.41 |
| lanternhold defeat | 1754 | 82 | 1104 | 34 | 30 | 264 | 8 | 0.37 |
| lanternhold king | 1586 | 89 | 1208 | 34 | 31 | 289 | 10 | 0.35 |
| lanternhold woods | 2894 | 85 | 340 | 57 | 33 | 131 | 6 | 0.39 |
| lanternhold menus | 1478 | 118 | 2204 | 45 | 39 | 500 | 39 | 0.33 |
| mossrun clear | 2608 | 385 | 1532 | 752 | 107 | 254 | 4 | 0.28 |
| mossrun run | 1563 | 239 | 1532 | 180 | 71 | 241 | 4 | 0.30 |
| mossrun wander | 1213 | 284 | 903 | 99 | 89 | 205 | 1 | 0.31 |
| siegegrid siege | 3166 | 315 | 5102 | 301 | 122 | 1698 | 38 | 0.39 |
| siegegrid hold | 3038 | 391 | 11258 | 157 | 154 | 4148 | 62 | 0.39 |

Geometric mean of the last column: 0.32. 38,855 ticks, of which
11,770 are late with 816-tcc and 4,728 with loomcc (the racing game, too
much for 60 ticks a second with either, has most of these).

## Progress by phase

| phase | loomcc/tcc clocks | loomcc/asm clocks (pairs) | loomcc/tcc bytes | equal |
|---|---:|---:|---:|---:|
| M5: first backend, no optimiser | 0.54 | 1.76 | 0.63 | 31/31 |
| M5 + correctness fixes from loomcc-tests (F11-F16) | 0.54 | 1.76 | 0.63 | 31/31 |
| M6a: IR clean-up (CFG simplify, copy propagation, def retargeting, DCE) | 0.51 | 1.68 | 0.62 | 31/31 |
| M6b: induction variables and indexes homed in X/Y | 0.50 | 1.66 | 0.62 | 31/31 |
| M6c: interprocedural direct page (a call clobbers only its callee tree's words), arguments written straight into callee homes | 0.45 | 1.48 | 0.51 | 31/31 |
| M6d: CPU multiplier/divider in the 16-bit helpers (software versions for interrupt context) | 0.42 | 1.41 | 0.54 | 31/31 |
| M6e: block layout (greedy traces) | 0.42 | 1.39 | 0.53 | 31/31 |
| M6f: loads folded into the next instruction's operand (`sbc [dp],y`), no bank copy on pointer increments | 0.41 | 1.36 | 0.52 | 31/31 |
| M6g: lazy 8-bit accumulator sections (consecutive byte stores share one `sep`) | 0.41 | 1.36 | 0.52 | 31/31 |
| M6h: range analysis re-folds non-negative signed indexes into indexed modes | 0.40 | 1.35 | 0.51 | 31/31 |
| M7a: whole-program inlining (small callees; single-call statics) | 0.39 | 1.30 | 0.50 | 31/31 |
| M7b: loop-invariant code motion (incl. loads the loop cannot write) and induction-variable strength reduction (`y*width` per row becomes an add) | 0.38 | 1.27 | 0.51 | 31/31 |
| M7c: branch-free compare results, clean 8-bit values, join-aware layout | 0.38 | 1.27 | 0.50 | 31/31 |
| M8 + F29/F30 fixes (re-entry saves only the caller's live frame words, by block move; no `n,s` offset past 255) | 0.38 | 1.28 | 0.51 | 31/31 |
| F34 fix (struct-return pointer and index-register arguments in the call's parallel move) | 0.38 | 1.28 | 0.51 | 31/31 |
| Byte-argument batching, unsigned compares of non-negative values (32 benchmarks with micro_recursion) | 0.39 | 1.27 | 0.51 | 32/32 |
| Widen once, scale once; copy-partner homes; scratch-pointer reuse | 0.37 | 1.22 | 0.49 | 32/32 |

(Geometric means. Lower is better; asm/tcc clocks is 0.32 for scale.)

The rows above are against 816-tcc 0.9.25 as Loom had it. The ones below are against the
816-tcc of PVSnesLib 4.8.0, whose code is much better, so the first and the third column cannot
be compared with those above (asm/tcc clocks: 0.48):

| state | loomcc/tcc clocks | loomcc/asm clocks (pairs) | loomcc/tcc bytes | equal |
|---|---:|---:|---:|---:|
| Before | 0.58 | 1.20 | 0.71 | 32/32 |
| Values and loads reused, register state across branches, known and needed bits, shifts by whole bytes, structures in registers, steps in memory | 0.55 | 1.12 | 0.65 | 32/32 |
| Pointers of 16 bits, loops that step and test one register, results made where they are wanted, short blocks copied over jumps | 0.54 | 1.11 | 0.65 | 32/32 |
| Values that loops find in A, X and Y, copies with one home, products of two words, faster division, choices without branches | 0.54 | 1.10 | 0.65 | 32/32 |
| Small functions copied into short loops, rows walked by one pointer, a map's row and column with one shift each, bytes compared without 8-bit mode | 0.53 | 1.09 | 0.65 | 32/32 |
| Counters' bounds known, bytes filled and copied two at a time, indexes in Y, long numbers read, changed and stored where they are, small signed numbers compared by their difference | 0.51 | 1.04 | 0.64 | 32/32 |


## Side by side: where the remaining gap comes from

### movement_box_blocked (Loom f0a6cd0): 816-tcc 279,504 clocks, hand asm 95,936, loomcc 89,628 (M7)

The inner loop, `for (x = first_x; x <= last_x; ++x) if (row[x] != 0) return 1;`:

816-tcc reloads every value from the stack and materialises the compare as a
0/1 in X before branching (about 30 instructions per cell):

```
__local_11:
lda -10 + __locals + 1,s      ; x
sta.b tcc__r0
lda -4 + __locals + 1,s       ; last_x
sta.b tcc__r1
ldx #1
lda.b tcc__r0
sec
sbc.b tcc__r1
tay
beq ++
bcc ++
+ dex
...                           ; stx r5 / txa / bne / brl, then row[x] through a
                              ; freshly built 4-byte pointer, then x++ via the stack
```

loomcc at M5 (first backend, 12 instructions per cell: direct page, fused
compare-branch, but the counter reloaded and a jump chain):

```
__b12: lda.b $0c        ; x
       cmp.b $08        ; last_x
       beq __b13
       bcs __b15
__b13: ldy.b $0c
       lda [$00],y      ; row[x]
       and.w #$ff
       bne __b16        ; solid
       bra __b17        ; -> __b14 (a jump chain)
__b14: lda.b $0c
       inc a
       sta.b $0c
       bra __b12
```

loomcc at M7 (7 instructions per cell): the counter lives in Y (X/Y homes),
the loop is rotated (test at the bottom), and the row multiply is gone from
the loop (strength reduction turns `y * collision_width` into an add per
row, and the one remaining multiply uses the CPU multiplier):

```
__b9:  lda [$00],y      ; row[x]
       and.w #$ff
       beq __b10
       ...              ; return 1
__b10: iny
       cpy.b $08        ; x <= last_x
       bcc __b9
       beq __b9
```

Hand assembly (5 instructions per cell): Y as counter too, and the whole loop
runs in 8-bit accumulator mode so the byte test needs no `and #$ff`:

```
loom_pvs_movement_cell:
  cpy.b tcc__r2
  beq loom_pvs_movement_read
  bcs loom_pvs_movement_row_next
loom_pvs_movement_read:
  lda.b [tcc__r5],y
  beq loom_pvs_movement_next_cell
  brl loom_pvs_movement_solid
loom_pvs_movement_next_cell:
  iny
  bra loom_pvs_movement_cell
```

loomcc now beats the hand code here overall (fewer instructions: its outer
loop and bounds checks are tighter), while its inner loop still pays the
`and #$ff` and a two-branch `<=`.

### What closed the gap, M5 -> M7 (loomcc/asm clocks 1.76 -> 1.27)

| step | effect |
|---|---|
| IR clean-up (copy propagation, def retargeting, jump threading with loop rotation) | 1.76 -> 1.68 |
| interprocedural direct page: a call clobbers only its callee tree's DP words; arguments written straight into callee homes | 1.66 -> 1.48 (largest single step) |
| CPU multiplier/divider | 1.48 -> 1.41 |
| layout, load folding into operands, range analysis | 1.41 -> 1.35 |
| whole-program inlining | 1.35 -> 1.30 |
| LICM + strength reduction | 1.30 -> 1.27 |

### Where the remaining 1.27x comes from

1. **Algorithmic differences in the pairs.** Several hand routines are not the
   same algorithm as the C they replaced: oam_batch (2.3x) validates less per
   entry, board_drop/board_paint (2.1x) fuse the shape paint, the tilemap
   words and the dirty spans into one pass where the C calls helpers per
   cell. loomcc executes the C faithfully; no compiler closes these.
2. **8-bit loops.** Byte loops stay in 16-bit mode with `and #$ff` on each
   byte read; the hand code switches the whole loop to 8-bit. loomcc's 8-bit
   sections are local (consecutive byte stores share a `sep`) but do not yet
   span loops.
3. **Register pressure at calls to code outside the unit.** A call to
   816-tcc code or hand assembly clobbers every direct-page scratch word, so
   values live across it go to the static frame (bank $7E absolute, one
   cycle more per access and one byte more per instruction).
4. **Two-branch unsigned `<=`/`>`** (`bcc; beq`) where the hand code arranges
   the comparison the other way round.

## External test suite (loomcc-tests)

The suite is in [tests/](../tests/README.md) (formerly the separate loomcc-tests
repository); its findings are in tests/docs/FINDINGS.md.

| run | t1-pp | t2-parse | t3-sema | t4-exec | t5-snes | t6-loom | t7-random | total pass |
|---|---|---|---|---|---|---|---|---|
| M5 (2026-09-26) | 379/458 | 75/79 | 77/86 | 220/234 | 17/17 | - | - | 767/874 |
| M6c + correctness fixes (F17, F18, loop, Q1, Q2, diagnostics) | 448/458 | 79/79 | 85/87 | 299/316 | 17/17 | 31/31 | 80/80 | 1039/1068 |
| M7c (suite has grown to 2422 tests) | 449/460 | 303/309 | 300/303 | 1191/1214 | 17/17 | 39/39 | 80/80 | 2379/2422 |
| M8 (recursion, 32-bit ops, re-entry through foreign code) | 449/460 | 303/309 | 300/303 | **1210/1216** (0 fail, 6 xfail) | **32/33** (0 fail, 1 xfail) | 39/39 | 80/80 | 2413/2440 |
| M8 + F29/F30 (suite now 2473 tests; 3 unresolved are the suite's own unfinished t6 tests) | 449/460 | 303/309 | 300/307 | **1212/1218** (0 fail) | **47/48** (0 fail) | 48/51 | 80/80 | 2439/2473 |
| F34 (suite merged into this repo as tests/; 2475 tests) | 449/460 | 303/309 | 300/307 | **1214/1220** (0 fail, 6 xfail) | **47/48** (0 fail, 1 xfail) | **51/51** | 80/80 | 2444/2475 |
| Widen once, scale once (2499 tests) | 452/460 | 309/309 | 311/311 | **1230/1236** (0 fail, 6 xfail) | **51/52** (0 fail, 1 xfail) | **51/51** | 80/80 | 2484/2499 |

Since M8 no execution test fails (t4-exec, t5-snes, t6-loom, t7-random).
The 6 failures in the latest run are all preprocessor findings (t1:
`__VA_OPT__` details and deferred rescans).
The 22 failures after F34 are open front-end findings (F3, F4, F23, F27,
F31's two crashes on an enumerator of LLONG_MAX, F32, F33). Earlier notes: t1 failures are `__VA_OPT__`
details, one deferred-rescan hide-set case, and two mcpp edge diagnostics.

## M8: Cliffside built with loomcc (2026-09-26)

**The whole Cliffside release ROM builds with loomcc**: all 27 C units
(Loom's portable runtime, the pvsneslib backend C, the generated tables
and schedule, and the game's own hook) compiled as one program with
inlining across units, beside Loom's unchanged hand assembly (body.asm,
oam.asm, scene.asm, movement.asm, board.asm, vblank.asm) and PVSnesLib's
crt0/libc, linked with wlalink. No unit needed 816-tcc
(docs/results/m8/units-loomcc.json).

Method (testbed/loom-build): a scratch copy of examples/cliffside was
packaged by `loom-automation` (open_room + package_release); the runtime
sources were snapshotted at Loom ec0f2a8 plus the working-tree change
recorded in docs/results/m8/runtime-provenance.txt. `build.py` rebuilds the
ROM from that snapshot with Loom's exact pipeline: its 816-tcc build is
**byte-identical** to the ROM Loom itself packaged, so the loomcc build
differs only in the compiler. Nothing was written inside the Loom repo.

### Behaviour

A faster build reaches each tick in fewer frames (it boots 15 frames
sooner, and a tick that lagged no longer does), so the frame-timed script
presses buttons during different ticks. Like Loom's own scripts/tick-trace.py,
`tickcompare.py` converts the script to the tick clock (each span's buttons
held until the tick counter reaches the span's end) and compares:

| check | result |
|---|---|
| debug builds: the 108-byte witness `loom_project_debug_state` after every tick (all bytes but `tick_started` at 106) | **813 ticks, 0 differ** |
| debug builds: the sequence of distinct presented frames | **582 = 582, identical** |
| release builds: the sequence of distinct presented frames (tick counter `logical_tick_count` from the runtime state) | **583 = 583, identical** |

Frame-for-frame screenshot equality does not hold and cannot: in the
debug 816-tcc build 34 ticks take three frames where loomcc takes two, so
the same image is presented one frame later relative to the tick counter.
Every image and every witness byte agree once time is measured in ticks.

(Re-verified on the final ROMs after the M8 interop fixes: identical
results. Q2 is also confirmed under Loom's exact include order and flags:
`testbed/loom-build/q2-int32.c` includes `<snes.h>`, `<loom/runtime.h>`,
`<stdint.h>` and `<stddef.h>` and asserts `sizeof(int32_t) == 4`,
`sizeof(int16_t) == 2`, `sizeof(size_t) == 2`.)

### Speed (Loom's measure: release ROM, frames 400-1000 of scripts/full-speed/cliffside.json)

| | instructions a frame | waiting | instructions a tick |
|---|---:|---:|---:|
| 816-tcc (tick_frames 2, 300 ticks) | 7019 | 1377 | **11,284** |
| loomcc (tick_frames 2, 300 ticks) | 6263 | 2285 | **7,956** (-29.5%) |

The 60 Hz budget is about 8,000 instructions a tick: the loomcc build is
inside it.

At **tick_frames 1** (same sources, `tick_frames = 1`), lag frames counted by
`lag_frame_counter` ($7E0035):

| | lag frames in 400-1000 | lag frames, whole run (1626 frames) |
|---|---:|---:|
| 816-tcc | 82 (13.7%) | 195 |
| loomcc | **3 (0.5%)** | 23 |

Memory: loomcc's C code is 72,256 bytes against 816-tcc's 147,737 (0.49x);
read-only data 5,253 against 4,244; the compiled stack (static frames) takes
**312 bytes** of bank $7E WRAM.

### Where the gain came from (instructions a tick, by unit)

After inlining, a callee's code counts in the unit it was inlined into (so
camera.c's work shows up in its callers). Loom's hand assembly is
unchanged and costs the same in both builds; it is now 5,738 of the 7,956.
The C part went from 5,546 to 2,219 instructions a tick (2.5x fewer).

| unit | 816-tcc instr/tick | loomcc instr/tick | saved |
|---|---:|---:|---:|
| runtime/src/mode1.c | 1042 | 463 | 579 |
| .loom/generated/src/runtime_schedule.c | 783 | 368 | 415 |
| runtime/src/ui.c | 585 | 202 | 384 |
| runtime/backends/pvsneslib/src/runtime-adapter.c | 392 | 31 | 361 |
| runtime/src/scene.c | 515 | 157 | 358 |
| runtime/src/animation.c | 308 | 116 | 192 |
| runtime/src/movement.c | 314 | 125 | 189 |
| runtime/src/frame-shell.c | 245 | 78 | 167 |
| runtime/src/actor.c | 245 | 109 | 136 |
| runtime/src/combat.c | 208 | 77 | 131 |
| runtime/backends/pvsneslib/src/frame-transaction.c | 97 | 6 | 91 |
| runtime/src/audio.c | 79 | 1 | 78 |
| (other) | 267 | 212 | 55 |
| project/Code/Portable/cliffside.c | 87 | 32 | 55 |
| (asm / library) | 55 | 1 | 54 |
| runtime/src/camera.c | 54 | 0 | 54 |
| runtime/src/frame-build.c | 268 | 234 | 34 |
| .loom/generated/target/pvsneslib/assets.asm | 11 | 0 | 11 |
| runtime/src/adventure.c | 6 | 0 | 6 |
| runtime/src/game.c | 5 | 0 | 5 |
| runtime/backends/pvsneslib/src/vblank.asm | 234 | 234 | 0 |
| runtime/backends/pvsneslib/src/scene.asm | 241 | 241 | 0 |
| (loomcc helpers) | 0 | 1 | -1 |
| runtime/backends/pvsneslib/src/oam.asm | 1953 | 1959 | -6 |
| runtime/backends/pvsneslib/src/startup.c | 0 | 6 | -6 |
| runtime/backends/pvsneslib/src/body.asm | 3289 | 3304 | -15 |
| **total (excluding waits)** | **11284** | **7957** | **3327** |


## M9: Cliffside, Lantern Road and Stack built with loomcc (2026-09-26)

All three of Loom's samples build with loomcc, with no C unit left to
816-tcc (Cliffside 27 units, Lantern Road 29, Stack 27). Each ROM runs its
sample's full-speed script to the end with the same behaviour as the 816-tcc
build. Method as in M8 (`testbed/loom-build/measure.py`):
- each sample is packaged by `loom-automation` from a scratch copy of
  Loom's `examples/<sample>` at Loom 0f755e0, whose runtime, examples and
  scripts are unchanged at 74317ad;
- each 816-tcc rebuild is **byte-identical** to the ROM Loom packaged;
- loomcc builds the same units with Loom's hand assembly unchanged.

This measures loomcc after the F29, F30 and F34 fixes. Raw data is in
`docs/results/m9/<sample>/`: `summary.json`, `perunit.md` and
`tickcompare.txt`.

### Speed and 60 Hz lag

Instructions a tick use Loom's measure: release ROM, instructions per frame
minus the wait loops, scaled by frames per tick. The window is frames
400-1000 of `scripts/full-speed/<sample>.json`. Stack's script ends at
frame 968, so it is measured the way Loom's `scripts/full-speed.sh`
measures it: from the end of the boot span plus 20 frames to the last
frame, which is frames 180-967.

At `tick_frames = 1` a tick that overruns a frame is a lag frame, counted
by `lag_frame_counter` ($7E0035). Stack ships at `tick_frames = 1`; for
Cliffside and Lantern Road, a copy with `tick_frames = 1` is built from
the same sources.

| sample (shipped tick_frames) | 816-tcc instr/tick | loomcc instr/tick | change | lag at tick_frames 1, 816-tcc | lag at tick_frames 1, loomcc |
|---|---:|---:|---:|---:|---:|
| Cliffside (2) | 10,622 | **7,346** | -30.8% | 54 of 600 frames (9.0%); 126 in the whole run | **2 (0.3%)**; 22 |
| Lantern Road (2) | 6,911 | **3,836** | -44.5% | 12 of 600 (2.0%); 39 | **6 (1.0%)**; 20 |
| Stack (1) | 6,696 | **3,581** | -46.5% | 18 of 787 (2.3%); 46 | **8 (1.0%)**; 23 |

In the Stack window loomcc completes 779 ticks and 816-tcc 769.

Cliffside's numbers are lower than in M8 (816-tcc 11,284 → 10,622, loomcc
7,956 → 7,346) because Loom's own PERF-004 work moved more of the runtime
into assembly between the two snapshots. loomcc keeps a 31% cut over the
faster baseline.

With loomcc every sample runs at 60 Hz with at most 1% lag frames. Only
Cliffside was over budget with 816-tcc (9% lag); with loomcc it has 2 lag
frames in 600.

### Behaviour (debug builds, tick clock)

Each comparison uses `tickcompare.py`, as in M8: the frame script is
converted to the tick clock, then the 108-byte witness is compared after
every tick and the sequences of distinct presented frames are compared.

| sample | ticks compared | witness bytes that differ | distinct images |
|---|---:|---:|---|
| Cliffside | 813 | **0** | 582 = 582, identical |
| Lantern Road | 1000 | **0** | 303 = 303, identical |
| Stack | 968 | **0** | 104 = 104, identical |

### Where the instructions went (per unit)

The full tables are in `docs/results/m9/<sample>/perunit.md`. After
inlining, a callee's work is charged to the unit it was inlined into. Some
patterns:
- In every sample, **the C part of the tick falls to 40-51% of 816-tcc's**:
  Cliffside 5,486 → 2,189, Lantern Road 6,276 → 3,196, Stack 5,251 → 2,136.
  Here "C part" is everything except the hand assembly, which costs the
  same in both builds.
- The biggest single savings are in these units:
  - `mode1.c` (-528 Cliffside, -513 Lantern Road);
  - `board.c` (Stack, -721);
  - `ui.c` (-384 to -445);
  - `runtime-adapter.c` (about -360 to -415: its wrappers inline away);
  - the generated `runtime_schedule.c` (-260 to -415).
- Stack's table has two misleading rows. In the 816-tcc ROM, part of
  mode1.c's code follows the label `loom_generated_asset_h0010_c0000_end`
  and has no symbol of its own, so the profiler charges it to `assets.asm`
  (487). Counted together, mode1 costs 643 under 816-tcc and 317 under
  loomcc.

Now that the C code has shrunk, the remaining cost is mostly Loom's
assembly:
- Cliffside: `body.asm` and `oam.asm`, 4,681 of 7,346;
- Stack: `board.asm`, `vblank.asm` and `oam.asm`, 1,435 of 3,581.

## Recursion with real frames (2026-09-26)

Recursive functions now get frames on the hardware stack (PLAN §9), so
each activation has its own locals, address-taken ones included. The new
tests in `tests/tests/t4-exec/recursion/` cover address-taken locals passed
down the recursion, mutual recursion, 90 levels deep (about 5.9 KB of
stack), recursion through a function pointer with a struct result, and
tail recursion 30,000 deep. Six of the seven fail with the previous
compiler; all pass now.

Benchmark `micro_recursion`: a flood fill (four recursive calls per cell), a
recursive-descent evaluator (three mutually recursive functions) and a
binary-tree sum with an out-parameter per level.

| | code bytes | instructions | clocks |
|---|---:|---:|---:|
| 816-tcc | 1,442 | 7,324 | 192,932 |
| loomcc | 1,185 | 5,529 | **168,360** (0.87x) |

The gain is smaller than on the other benchmarks (0.39x geometric mean)
because every recursive call costs a frame. A call is about 19
instructions of overhead: the pushes, `jsl`, and `phd`/`tcd` in; the
reverse on the way out. The body code is the usual loomcc code.

None of the other 31 benchmarks, and none of Cliffside, Lantern Road and
Stack, recurses. Their loomcc builds are byte-identical before and after.

## Two small code-generation gains, checked on the tick clock (2026-09-26)

Two code-generation changes, applied only after Cliffside, Lantern Road and
Stack still matched 816-tcc on the tick clock (witness 813, 1000 and 968
ticks, 0 bytes differ; distinct image sequences identical):

- **Byte-argument batching:** consecutive 8-bit argument pushes share one
  `sep` instead of a `sep`/`rep` pair each.
- **Unsigned compares for non-negative values:** a signed comparison of
  values that cannot be negative, proved without assuming that signed
  arithmetic never overflows (widened bytes, masks, logical shifts),
  becomes an unsigned one, so the `eor #$8000` on each side goes.

| | before | after |
|---|---:|---:|
| Cliffside instr/tick | 7,346 | **7,326** |
| Lantern Road instr/tick | 3,836 | **3,828** |
| Stack instr/tick | 3,581 | **3,546** |
| micro_recursion clocks (816-tcc 192,932) | 168,360 (0.87x) | **162,212 (0.84x)** |
| loomcc/asm clocks, 24 pairs (geometric mean) | 1.28x | **1.27x** |

13 of the 32 benchmarks got faster (by 0.2 to 5.3%) and none slower; all 32
agree with host, 816-tcc and hand assembly. At `tick_frames = 1`, loomcc's
Lantern Road lag in frames 400-1000 went from 6 to 5; Cliffside (2) and
Stack (8) are unchanged. Raw data is in `docs/results/m9-perf/` and
`docs/results/perf-batch8-unsigned-bench.json`.

## Private game corpus (2026-09-27)

Six Loom games made separately from the samples, larger and denser than
them, all shipping at `tick_frames = 1`. They are private: their files,
art, code and ROMs are not in this repository, only these numbers. Method
as in M9:
- each project was copied, never modified in place, and packaged by
  loom-automation;
- the runtime was copied from Loom's working tree right after packaging
  (Loom HEAD 36583ce);
- each game was rebuilt by `build.py` with 816-tcc (byte-identical to
  Loom's own ROM for all six) and with loomcc, which compiled every C
  unit, the games' own hooks included;
- the input came from each game's ROM test (`test2script.py`).

The window is frames 400-1000, or, for a test shorter than 1000 frames,
from the end of the boot span plus 20 frames to the end (as for Stack).

| game | C units | 816-tcc instr/tick | loomcc instr/tick | change | lag frames in window, 816-tcc | lag frames in window, loomcc | tick-clock comparison |
|---|---:|---:|---:|---:|---|---|---|
| Thornvale | 29 | 9,798 | **5,477** | -44% | 96 of 600 (16%) | **2 (0.3%)** | 2,232 ticks, witness equal; 1,605 = 1,605 images |
| Twin Wings | 27 | 8,482 | **2,665** | -69% | 97 of 600 (16%) | **0** | 1,120 ticks, equal; 167 = 167 |
| Plumber Plains | 27 | 21,122 | **12,018** | -43% | 323 of 600 (54%) | **204 (34%)** | 1,581 ticks, equal; 1,411 = 1,411 |
| Panel Garden | 28 | 18,154 | **6,394** | -65% | 102 of 275 (37%) | **4 (1.5%)** | 433 ticks, equal; 29 = 29 |
| Ember Depths | 27 | 10,066 | **6,283** | -38% | 15 of 332 (4.5%) | **1 (0.3%)** | 486 ticks, equal; 306 = 306 |
| Verdant Keep | 27 | 19,811 | **10,253** | -48% | 250 of 499 (50%) | **33 (6.6%)** | 646 ticks, equal; 422 = 422 |

**Behaviour.** loomcc and 816-tcc agree on every game: the debug witness
is identical on every tick and the distinct presented images are
identical in sequence. One Thornvale comparison first showed 1,605 images
against 1,593 with equal witnesses, and a rerun gave 1,605 = 1,605:
screen capture under load. `measure.py` now reruns the comparison when
only the images differ.

**60 Hz.** With loomcc, four of the six run at 60 Hz with at most 0.3-1.5%
lag frames (Thornvale, Twin Wings, Panel Garden, Ember Depths); with
816-tcc only Ember Depths comes close. The two that still lag:
- **Plumber Plains** (34% lag frames): Loom's hand assembly is about 8,700
  of loomcc's 12,018 instructions a tick (`body.asm`, collision, 6,400;
  `oam.asm` 1,800). The C loomcc compiles is about 3,300, so no compiler
  change can bring this game to 60 Hz; its collision assembly is the
  bottleneck.
- **Verdant Keep** (6.6%): the actor code in C is the largest item (actor.c
  8,015 -> 2,789 instructions a tick), then hand assembly (`body.asm` and
  `oam.asm`, about 4,800). The C part is where further compiler gains
  would show.

**Where loomcc saves most.** The same runtime modules as in the samples:
- `mode1.c` and `ui.c` fall to a third or less;
- the pvsneslib adapter's wrappers inline away;
- `actor.c` falls from 8,015 to 2,789 in Verdant Keep;
- the games' own C hooks shrink by 2.3-3.2x (Panel Garden's hook from
  about 11,900 to about 3,700 instructions a tick). In the per-unit
  tables that hook appears under `assets.asm`: its code follows an asset
  label and has no symbol of its own in loomcc's build.

At `tick_frames = 1` the two builds complete different numbers of ticks
in the same frames, so the per-unit rows compare slightly different
stretches of play. The hand-assembly rows (identical code in both builds)
differ by up to about 10% for that reason.

## Widen once, scale once (2026-10-02)

Three code-generation changes for byte-indexed code (Loom's pools are
indexed by a u8 slot), each checked on the tick clock in all nine games
before it was kept:

- **Widen once, scale once** (`crates/opt/src/widen.rs`). Lowering widens
  a byte at every use and every access scales its own index, so a slot
  used across a large body was reloaded, masked and shifted before each
  access. A byte register defined once and widened at least twice now gets
  one widened copy; an index used with the same scale at least twice gets
  one shifted copy, and the accesses index with scale 1; and a compare of
  two widened bytes compares the bytes.
- **Copy-partner homes**: the allocator gives a register the direct-page
  word of a register it is copied from or widened from, when that word is
  free, so the copy costs nothing.
- **Scratch-pointer reuse**: a pointer staged in the scratch pointer
  ($1c) for an access is reused by the next access through it until
  something can change it.

The suite is unchanged (2484/2499; the 6 failures are the preprocessor
findings), and four randomised campaigns found no disagreement: 1,690
loomcc results over 845 programs, including Loom-shaped, recursive,
two-module/NMI and Csmith programs (tests/t7-random/README.md, round 6).

### Benchmarks

Against the previous loomcc (e8cf17a), on the same harness: **21 of the
32 benchmarks are faster, 11 are unchanged and none is slower**. All 32
still produce identical result words in every variant (host, 816-tcc,
hand assembly, loomcc). Raw data: `docs/results/widen-before-bench.json`
and `docs/results/widen-bench.json`.

| | before | after |
|---|---:|---:|
| loomcc/asm clocks, 24 pairs (geometric mean) | 1.27x | **1.22x** |
| loomcc/asm instructions | 1.29x | **1.23x** |
| loomcc/asm bytes | 1.43x | **1.35x** |
| loomcc/816-tcc clocks, 32 benchmarks | 0.39x | **0.37x** |

| bench | loomcc clocks before | after | change |
|---|---:|---:|---:|
| oam_finish | 44,904 | 36,380 | -19.0% |
| player2_position | 10,556 | 9,276 | -12.1% |
| actor_body_step | 201,596 | 180,436 | -10.5% |
| board_paint | 81,424 | 73,948 | -9.2% |
| board_drop | 108,260 | 100,344 | -7.3% |
| solid_actor_query | 76,364 | 70,916 | -7.1% |
| animation_pass | 91,768 | 86,488 | -5.8% |
| oam_stage | 74,796 | 71,588 | -4.3% |
| player_tick | 112,676 | 108,096 | -4.1% |
| surface_flush | 77,132 | 73,952 | -4.1% |
| layer_scroll | 75,084 | 72,228 | -3.8% |
| micro_index | 59,104 | 56,848 | -3.8% |
| oam_batch | 79,304 | 76,600 | -3.4% |
| board_fill | 89,556 | 87,972 | -1.8% |
| micro_recursion | 162,212 | 159,788 | -1.5% |
| micro_switch | 50,072 | 49,452 | -1.2% |
| display_block | 47,848 | 47,364 | -1.0% |
| body_probe_x | 72,056 | 71,384 | -0.9% |
| player_sprite | 28,116 | 28,036 | -0.3% |
| camera_follow | 96,228 | 96,192 | -0.04% |
| (11 others) | | | 0.0% |

**micro_recursion.** A first version made micro_recursion slower than
before (163,056 clocks against 162,212). Two causes, both fixed:
- In the binary-tree walk the index `i*4` became a shifted copy, which
  range analysis did not know was non-negative, so the accesses went
  through a pointer built per access instead of `[p],y`. A byte shifted
  left by at most 7 is now known non-negative.
- In the flood fill, the byte parameters were widened once into new
  words. A recursive function's frame on the hardware stack already masks
  byte parameters on entry, so each widening was free and the shared copy
  only added a move per call. Parameters of recursive functions are no
  longer widened.

The same first version also miscompiled a byte read through a loop's
back edge before its redefinition (the shared copy was computed at the
loop head, above the redefinition). The copy is now placed at the common
dominator of its uses only when the definition dominates every use, and
otherwise right after the definition; the IR test programs cover it.

### The nine games

Loom's three samples and the six private games of the corpus above,
built from a Loom snapshot of 2026-10-02 (packaged with 816-tcc and
byte-identical to Loom's ROM in all nine), each built with the previous
loomcc and with this one. Instructions a tick use the release ROMs and
the windows of the earlier sections. The debug build of this loomcc is
compared on the tick clock with the debug 816-tcc build.

| game (tick_frames) | before | after | change | tick clock against 816-tcc |
|---|---:|---:|---:|---|
| Cliffside (2) | 7,971 | **7,898** | -0.9% | 813 ticks, witness equal; 582 = 582 images |
| Lantern Road (2) | 4,274 | **4,191** | -1.9% | 1,000 ticks, equal; 303 = 303 |
| Stack (1) | 3,993 | **3,925** | -1.7% | 968 ticks, equal; 104 = 104 |
| Thornvale (1) | 2,893 | **2,841** | -1.8% | 2,232 ticks, equal; 19 = 19 |
| Twin Wings (1) | 2,985 | **2,869** | -3.9% | 1,120 ticks, equal; 167 = 167 |
| Plumber Plains (1) | 12,427 | **12,079** | -2.8% | 1,581 ticks, equal; 1,411 = 1,411 |
| Panel Garden (1) | 6,727 | 6,783 | +0.8% | 433 ticks, equal; 29 = 29 |
| Ember Depths (1) | 6,616 | **6,546** | -1.1% | 486 ticks, equal; 306 = 306 |
| Verdant Keep (1) | 10,585 | **9,940** | -6.1% | 646 ticks, equal; 422 = 422 |

Geometric mean -2.2%. Lag frames in the window at tick_frames 1 are
unchanged except Verdant Keep (33 to 24) and Plumber Plains (204 to 207).
Verdant Keep, whose actor code in C is its largest cost, gains most.

**Panel Garden** is 0.8% slower, all of it in the game's own hook (one
large function, about 3,700 instructions a frame). A small helper it calls
eleven times shrank under the inlining threshold and is now inlined. The
hook already keeps most values in its static frame, so the inlined
arguments become byte copies between frame words: about 40 more
`lda`/`sta` pairs a frame than the calls cost. This is an inlining-cost
question rather than a widening one (raising the widening thresholds does
not change it), left for later.

The numbers are not comparable with the corpus table above: Loom's
runtime has changed since (more of it is assembly), and the measure now
leaves out only the waits the profiler names. Since Loom 849ee43 the
VBlank spin is its own routine, `loom_pvs_vblank_pass`, and
`loom_port_frame_wait` is real work; `tickcost.py` and `perunit.py` now
take the wait list from the profiler (before this fix, the spin counted
as work at tick_frames 2: Cliffside measured 12,211 instead of 7,971).
Raw data for the samples is in `docs/results/widen/<sample>/`.

## Current table (widen once, scale once, 2026-10-02)

| bench | kind | equal | tcc bytes | tcc instr | tcc clocks | asm bytes | asm instr | asm clocks | loomcc bytes | loomcc instr | loomcc clocks | loomcc/tcc clocks | loomcc/asm clocks | cstack bytes |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| actor_body_step | pair | yes | 3613 | 5571 | 243808 | 1331 | 2033 | 161492 | 1973 | 2728 | 180436 | 0.74 | 1.12 | 24 |
| animation_pass | pair | yes | 404 | 6031 | 214404 | 307 | 2913 | 120660 | 194 | 2264 | 86488 | 0.40 | 0.72 | 16 |
| board_drop | pair | yes | 3733 | 10585 | 246772 | 1011 | 1842 | 51536 | 1537 | 1686 | 100344 | 0.41 | 1.95 | 38 |
| board_fill | pair | yes | 2477 | 8511 | 222912 | 558 | 2308 | 64244 | 972 | 3144 | 87972 | 0.39 | 1.37 | 18 |
| board_fit | pair | yes | 568 | 10404 | 232208 | 346 | 2232 | 66228 | 318 | 4714 | 95144 | 0.41 | 1.44 | 10 |
| board_paint | pair | yes | 3061 | 7953 | 188976 | 746 | 1381 | 39052 | 1184 | 3170 | 73948 | 0.39 | 1.89 | 24 |
| body_probe_x | pair | yes | 739 | 6813 | 154716 | 242 | 2082 | 51572 | 425 | 2906 | 71384 | 0.46 | 1.38 | 14 |
| body_scan_ceiling | pair | yes | 422 | 5533 | 127932 | 186 | 2037 | 48848 | 215 | 2275 | 54684 | 0.43 | 1.12 | 8 |
| body_scan_floor | pair | yes | 979 | 9451 | 213520 | 301 | 3146 | 75280 | 512 | 3779 | 92476 | 0.43 | 1.23 | 22 |
| camera_follow | pair | yes | 4021 | 9570 | 239684 | 1436 | 2087 | 66584 | 2149 | 2878 | 96192 | 0.40 | 1.44 | 28 |
| contact_scan | pair | yes | 802 | 7727 | 195316 | 390 | 2608 | 89748 | 305 | 2255 | 68188 | 0.35 | 0.76 | 16 |
| display_block | pair | yes | 948 | 4575 | 123584 | 186 | 844 | 27608 | 354 | 1582 | 47364 | 0.38 | 1.72 | 14 |
| layer_scroll | pair | yes | 1871 | 8555 | 214524 | 506 | 2555 | 77696 | 765 | 1712 | 72228 | 0.34 | 0.93 | 26 |
| movement_box_blocked | pair | yes | 375 | 11201 | 279504 | 157 | 3485 | 95936 | 284 | 3175 | 89628 | 0.32 | 0.93 | 18 |
| oam_batch | pair | yes | 2651 | 9020 | 240604 | 515 | 1496 | 35196 | 1009 | 3045 | 76600 | 0.32 | 2.18 | 4 |
| oam_finish | pair | yes | 654 | 5320 | 128864 | 181 | 1087 | 24852 | 223 | 1590 | 36380 | 0.28 | 1.46 | 0 |
| oam_stage | pair | yes | 1292 | 7484 | 186392 | 355 | 1934 | 50832 | 502 | 2596 | 71588 | 0.38 | 1.41 | 4 |
| player2_position | pair | yes | 287 | 799 | 20512 | 127 | 282 | 11952 | 83 | 213 | 9276 | 0.45 | 0.78 | 8 |
| player_sprite | pair | yes | 545 | 2928 | 67216 | 236 | 711 | 25288 | 269 | 1003 | 28036 | 0.42 | 1.11 | 30 |
| player_tick | pair | yes | 8995 | 8135 | 200464 | 2750 | 2606 | 81004 | 5177 | 3537 | 108096 | 0.54 | 1.33 | 46 |
| scene_trigger_scan | pair | yes | 386 | 8287 | 217380 | 145 | 2300 | 64964 | 173 | 2508 | 67748 | 0.31 | 1.04 | 10 |
| solid_actor_query | pair | yes | 1749 | 9750 | 230524 | 536 | 3549 | 111652 | 680 | 2746 | 70916 | 0.31 | 0.64 | 26 |
| surface_flush | pair | yes | 2040 | 8420 | 217636 | 677 | 1727 | 49360 | 859 | 2853 | 73952 | 0.34 | 1.50 | 28 |
| witness_hash | pair | yes | 126 | 8388 | 231036 | 72 | 2310 | 47956 | 143 | 2366 | 60276 | 0.26 | 1.26 | 6 |
| micro_calls | micro | yes | 872 | 2882 | 80444 | - | - | - | 498 | 959 | 30596 | 0.38 | - | 20 |
| micro_index | micro | yes | 840 | 8803 | 220124 | - | - | - | 369 | 2356 | 56848 | 0.26 | - | 8 |
| micro_loops | micro | yes | 665 | 8637 | 234132 | - | - | - | 265 | 2322 | 57248 | 0.24 | - | 10 |
| micro_math | micro | yes | 1101 | 6406 | 155716 | - | - | - | 705 | 2505 | 61468 | 0.39 | - | 12 |
| micro_muldiv | micro | yes | 580 | 7877 | 185940 | - | - | - | 591 | 2137 | 53932 | 0.29 | - | 10 |
| micro_recursion | micro | yes | 1442 | 7324 | 192932 | - | - | - | 1100 | 5197 | 159788 | 0.83 | - | 6 |
| micro_struct | micro | yes | 1620 | 6123 | 178672 | - | - | - | 746 | 1543 | 44440 | 0.25 | - | 20 |
| micro_switch | micro | yes | 1180 | 5899 | 140404 | - | - | - | 484 | 1828 | 49452 | 0.35 | - | 6 |

32 benchmarks, 32 with identical result words in every variant.

Geometric means, loomcc relative to 816-tcc (all benchmarks): clocks 0.37x, instructions 0.33x, bytes 0.49x.
Geometric means, loomcc relative to hand assembly (the 24 pairs): clocks 1.22x, instructions 1.23x, bytes 1.35x.
For scale, hand assembly relative to 816-tcc: clocks 0.32x.
Compiled-stack WRAM: largest single benchmark 46 bytes; sum over all 530 bytes.
