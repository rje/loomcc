#!/usr/bin/env python3
"""Finds button presses that play a game well, for a play in its game.json.

    record.py GAME TAPE [--seed N] [--tries N]

GAME/game.json has under "tapes" for each tape: "start" (steps as in "plays"),
"ticks", "goal" (a C expression to make large, a long long) and "moves" (buttons
with weights). GAME/progress.h can
have functions for the goal. At each point this tries many ways to go on for a while on a
native build of the game, and keeps the beginning of the best. GAME/TAPE.tape
gets the presses; "tape TAPE" is then a step for "plays". Afterwards run
play.py GAME --update.
"""

import argparse
import json
import os
import random
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import play


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("game")
    ap.add_argument("tape")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--tries", type=int, default=60)
    args = ap.parse_args()
    info = json.loads((play.HERE / args.game / "game.json").read_text())
    tape = info["tapes"][args.tape]
    r = random.Random(args.seed)
    names, weights = zip(*((c.split("*")[0], int(c.split("*")[1])) for c in tape["moves"].split()))
    keep, look = tape.get("keep", 40), tape.get("look", 100)
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        source = play.HERE / args.game
        play.call([sys.executable, play.HERE / "kit/art.py", source / "art.txt", d])
        art = re.findall(r"extern const u8 (\w+)\[\]", (d / "art.h").read_text())
        (d / "art.c").write_text("#include <snes.h>\n" + "".join(f"const u8 {n}[1] = {{ 0 }};\n" for n in art))
        progress = f'#include "{source}/progress.h"\n' if (source / "progress.h").exists() else ""
        (d / "game_under_test.h").write_text(f'#include "{info["header"]}"\n{progress}#define GOAL {tape["goal"]}\n')
        play.call(["gcc", "-O1", "-w", "-fsigned-char", "-DHOST", f"-I{play.HERE}/host", f"-I{d}", f"-I{source}/src", f"-I{source}/src/kit",
                   *sorted({*(source / "src").glob("*.c"), *(source / "src/kit").glob("*.c")}), d / "art.c", play.HERE / "host/record.c", "-o", d / "game"])

        def goal(presses, ticks):
            text = f"{ticks}\n" + "".join(f"{t} {sum(play.KEYS[k] for k in b.split('+'))}\n" for t, b in presses)
            p = subprocess.run([d / "game"], input=text, capture_output=True, text=True, timeout=60)
            return int(p.stdout) if p.returncode == 0 else -(1 << 60)

        presses, at = play.script(tape["start"], source)
        plan = []
        with ThreadPoolExecutor(os.cpu_count() or 2) as pool:
            while at < tape["ticks"]:
                ways = [plan]
                for _ in range(args.tries):
                    # Half the ways go on from the best plan so far.
                    way = [p for p in plan if p[0] < at + r.randint(0, look)] if r.random() < 0.5 else []
                    t = way[-1][0] + r.randint(4, 30) if way else at
                    while t < at + look:
                        way.append((t, r.choices(names, weights)[0]))
                        t += r.choice((3, 5, 8, 12, 20, 30, 45))
                    ways.append(way)
                scores = list(pool.map(lambda w: goal(presses + w, at + look), ways))
                best = max(range(len(ways)), key=lambda i: scores[i])
                presses += [p for p in ways[best] if p[0] < at + keep]
                at += keep
                plan = [p for p in ways[best] if p[0] >= at]
                if at // keep % 10 == 0:
                    print(f"tick {at}: {scores[best]}", flush=True)
    out, last = [], None
    for t, b in presses:
        if b != last:
            out.append(f"{t}={b}")
            last = b
    (source / f"{args.tape}.tape").write_text(f"{at}\n" + "\n".join(" ".join(out[i:i + 12]) for i in range(0, len(out), 12)) + "\n")


if __name__ == "__main__":
    main()
