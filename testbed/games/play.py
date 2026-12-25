#!/usr/bin/env python3
"""Plays the games of this folder with 816-tcc's build and with loomcc's and
compares them tick by tick.

    PVSNESLIB_HOME=... testbed/games/play.py [GAME ...] [--ticks N] [--work DIR]
                       [--host] [--update] [--pictures N] [--shots N] [-j N]

Each build gets the same buttons in the same ticks of the game's own clock,
however many frames a tick takes. After every tick the game's variables and
sprites are compared, and after every fifth (--pictures) the screen. The variables
are also compared with a third build that uses neither compiler: the game's C
run on this machine with 16-bit int (clang and lli). GAME/expected.json has its
hashes, which --update writes. With --host, or when a build is not as expected,
it is run again, to name the variable and the tick.

The table shows the time a tick takes (in thousands of master clocks; a frame
has 357) and how many ticks missed their frame. Needs `cargo build --release`.
"""

import argparse
import hashlib
import json
import os
import random
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
RULES = ROOT / "pvsneslib/loomcc_rules"
LOOMCC = Path(os.environ.get("LOOMCC", ROOT / "target/release/loomcc"))
EMU = ROOT / "target/release/loomcc-emu"
FIXUP = ROOT / "tests/harness/host16/fixup.py"
KEYS = dict(b=0x8000, y=0x4000, select=0x2000, start=0x1000, up=0x800, down=0x400, left=0x200, right=0x100,
            a=0x80, x=0x40, l=0x20, r=0x10, none=0)
MARK = 50  # expected.json has a hash for this many ticks


class Bad(Exception):
    pass


def call(args, **kw):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, errors="replace", **kw)
    if r.returncode:
        raise Bad(f"{Path(str(args[0])).name} failed: " + " / ".join((r.stderr + r.stdout).strip().splitlines()[-4:])[:600])
    return r.stdout


def script(steps, folder):
    """The steps of a play as [(tick, buttons)] and its number of ticks.

    "30" waits, "4 a+right" holds buttons for 4 ticks, and
    "monkey TICKS SEED a*3 none*1 ..." presses at random with these weights and
    "tape NAME" plays what record.py found."""
    out, at = [], 0
    for step in steps:
        w = step.split()
        if w[0] == "tape":
            n, *presses = (folder / f"{w[1]}.tape").read_text().split()
            out += [(at + int(t), b) for t, b in (p.split("=") for p in presses)]
            at += int(n)
        elif w[0] == "monkey":
            r, end = random.Random(int(w[2])), at + int(w[1])
            names, weights = zip(*((c.split("*")[0], int(c.split("*")[1])) for c in w[3:]))
            while at < end:
                out.append((at, r.choices(names, weights)[0]))
                at += min(r.choice((2, 4, 8, 12, 20, 30)), end - at)
        else:
            out.append((at, w[1] if len(w) > 1 else "none"))
            at += int(w[0])
    return out, at


def build(game, work, rules, link=False):
    shutil.copytree(HERE / game, work, symlinks=False)
    # The state is read by name, also what the game does not use.
    state = json.loads((HERE / game / "game.json").read_text())["state"]
    flags = " ".join(["-Wno-pointer-sign", *(f"--export={n}" for n in state)])
    env = dict(os.environ, LOOMCC=str(LOOMCC), LOOMCCFLAGS=flags, LOOMCC_LINK=str(int(link)), PYTHONDONTWRITEBYTECODE="1")
    r = subprocess.run(["make", *([f"RULES={rules}"] if rules else [])], cwd=work, env=env, capture_output=True, text=True, errors="replace")
    roms = list(work.glob("*.sfc"))
    if r.returncode or not roms:
        lines = [l for l in (r.stdout + r.stderr).splitlines() if re.search(r"error|\*\*\*|unresolved", l, re.I)]
        raise Bad("build failed: " + " / ".join(lines[:4])[:600])
    symbols = {}
    for line in roms[0].with_suffix(".sym").read_text(errors="replace").splitlines():
        m = re.fullmatch(r"([0-9a-f]{2,4}):?([0-9a-f]{4}) (\w+)", line.strip())
        if m:
            symbols.setdefault(m[3], m[1] + m[2])
    return roms[0], symbols


def play_rom(built, state, sizes, pads, ticks, dump=None, shots=None, every=1, pictures=1):
    rom, symbols = built
    missing = [n for n in [*state, "game_tick"] if n not in symbols]
    if missing:
        raise Bad(f"no symbol {missing[0]} in {rom}")
    args = [EMU, "ticks", rom, "--clock", symbols["game_tick"], "--ticks", ticks, "--pictures", pictures,
            "--pad", ",".join(f"{t}={'' if b == 'none' else b}" for t, b in pads),
            "--state", ",".join(f"{symbols[n]}:{s}" for n, s in zip(state, sizes))]
    if dump:
        args += ["--dump", dump]
    if shots:
        shots.mkdir(parents=True, exist_ok=True)
        args += ["--shots", f"{shots}@{every}"]
    rows, dumps, lost = [], [], None
    for line in call(args).splitlines():
        w = line.split()
        if w[0] == "tick":
            rows.append((int(w[2]), int(w[3]), w[4], w[5:]))
        elif w[0] == "lost":
            lost = " ".join(w[1:])
        else:
            dumps.append(w[3])
    return rows, dumps, lost


def host(game, info, work):
    """Compiles the game for this machine; what comes back plays it."""
    source = HERE / game
    shutil.copytree(source / "src", work / "src", symlinks=False)
    call([sys.executable, HERE / "kit/art.py", source / "art.txt", work / "src"])
    names = re.findall(r"extern const u8 (\w+)\[\]", (work / "src/art.h").read_text())
    (work / "src/art.c").write_text('#include "art.h"\n'.join(["#include <snes.h>\n", ""]) + "".join(f"const u8 {n}[1] = {{ 0 }};\n" for n in names))
    clang = ["clang", "--target=msp430-none-elf", "-fsigned-char", "-std=c17", "-O0", "-w", "-S", "-emit-llvm", "-DHOST",
             f"-I{HERE}/host", f"-I{work}/src", f"-I{work}/src/kit"]
    units = []
    for c in sorted((work / "src").rglob("*.c")):
        units.append(work / f"{len(units)}.ll")
        call([*clang, c, "-o", units[-1]])

    def run(pads, ticks):
        d = Path(tempfile.mkdtemp(dir=work))
        (d / "game_under_test.h").write_text(
            f'#include "{info["header"]}"\n'
            + "#define REGIONS " + ", ".join(f"{{ (void *)&{n}, sizeof {n} }}" for n in info["state"])
            + "\n#define PADS " + ", ".join(f"{{ {t}, {sum(KEYS[k] for k in b.split('+'))} }}" for t, b in pads)
            + f"\n#define TICKS {ticks}\n")
        call([*clang, f"-I{d}", HERE / "host/host.c", "-o", d / "host.ll"])
        call(["llvm-link", "-S", *units, d / "host.ll", "-o", d / "all.ll"])
        call([sys.executable, FIXUP, "pre", d / "all.ll", d / "pre.ll"])
        call(["opt", "-S", "-passes=instcombine<no-verify-fixpoint>,sroa", d / "pre.ll", "-o", d / "opt.ll"])
        call([sys.executable, FIXUP, "post", d / "opt.ll", d / "final.ll"])
        p = subprocess.run(["lli", "-force-interpreter", d / "final.ll"], capture_output=True, timeout=600)
        n = 2 * len(info["state"])
        sizes = list(struct.unpack(f"<{n // 2}H", p.stdout[:n]))
        if p.returncode or len(p.stdout) != n + sum(sizes) * ticks:
            raise Bad("the game stopped on the host: " + p.stderr.decode(errors="replace")[:300])
        rows, at = [], n
        for _ in range(ticks):
            row = []
            for size in sizes:
                row.append(p.stdout[at:at + size])
                at += size
            rows.append(row)
        return sizes, [[f"{zlib.crc32(b):08x}" for b in r] for r in rows], rows

    return run


def marks(rows):
    """A hash for every MARK ticks of all that came before."""
    h, out = hashlib.sha256(), []
    for i, r in enumerate(rows, 1):
        h.update(" ".join(r).encode())
        if i % MARK == 0 or i == len(rows):
            out.append(h.hexdigest()[:12])
    return out


def first(a, b):
    return next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), None if len(a) == len(b) else min(len(a), len(b)))


def where(state, tick, a, b, da, db):
    """Names the variables that differ after a tick, and the first byte."""
    out = []
    for i, n in enumerate(state):
        if a[i] != b[i]:
            at = next((k // 2 for k in range(0, len(da[i]), 2) if da[i][k:k + 2] != db[i][k:k + 2]), 0)
            out.append(f"{n}[byte {at}] {da[i][at * 2:at * 2 + 8]} / {db[i][at * 2:at * 2 + 8]}")
    return f"after tick {tick + 1}: " + ", ".join(out[:4])


def check(game, args, work, pool):
    info = json.loads((HERE / game / "game.json").read_text())
    state = info["state"]
    expected_file = HERE / game / "expected.json"
    expected = json.loads(expected_file.read_text()) if expected_file.exists() else {}
    have_host = all(shutil.which(t) for t in ("clang", "lli", "llvm-link", "opt"))
    if (args.update or args.host) and not have_host:
        raise Bad("--host and --update need clang, lli, llvm-link and opt")
    run_host = args.update or args.host or args.ticks or set(expected) != set(info["plays"])
    builds = {"816-tcc": pool.submit(build, game, work / "tcc", None), "loomcc": pool.submit(build, game, work / "loomcc", RULES, args.link)}
    builds = {n: f.result() for n, f in builds.items()}
    host_run = host(game, info, work / "host") if have_host and run_host else None
    lock = threading.Lock()
    new = {}

    def one(name):
        pads, ticks = script(info["plays"][name], HERE / game)
        ticks = min(ticks, args.ticks or ticks)
        nonlocal host_run
        ref = None
        if host_run:
            sizes, ref, bytes_ = host_run(pads, ticks)
        elif name in expected:
            sizes = expected[name]["sizes"]
        else:
            raise Bad(f"{name} is not in expected.json, and there are no clang and lli")
        rows, problems = {}, []
        for n, b in builds.items():
            shots = work / f"shots-{name}-{n}" if args.shots else None
            rows[n], _, lost = play_rom(b, state, sizes, pads, ticks, shots=shots, every=args.shots or 1, pictures=args.pictures)
            if lost:
                problems.append((n, f"{n}: bytes for video memory came after vertical blanking: {lost}. The game does too much in it"))
        ours, tcc = rows["loomcc"], rows["816-tcc"]
        known = expected.get(name, {})
        if not args.update and known.get("ticks") == ticks:
            for n in rows:
                t = first(marks([r[3] for r in rows[n]]), known["marks"])
                if t is not None:
                    problems.append((n, f"{n} is not as expected.json says between ticks {t * MARK + 1} and {(t + 1) * MARK}"))
            with lock:
                if have_host and not ref and any(n in rows for n, _ in problems):
                    host_run = host_run or host(game, info, work / "host")
                    _, ref, bytes_ = host_run(pads, ticks)
        if ref:
            for n in rows:
                t = first([r[3] for r in rows[n]], ref)
                if t is not None:
                    da = [b.hex() for b in bytes_[t]]
                    db = play_rom(builds[n], state, sizes, pads, t + 1, dump=t + 1)[1]
                    problems.append((n, "host / " + n + " differ " + where(state, t, ref[t], rows[n][t][3], da, db)))
            if args.update:
                new[name] = {"sizes": sizes, "ticks": ticks, "marks": marks(ref)}
        t = first([r[2] for r in tcc], [r[2] for r in ours])
        if t is not None:
            bad = sum(a[2] != b[2] for a, b in zip(tcc, ours))
            problems.append(("both", f"{bad} pictures differ, first the one of tick {t + 1}"))
        cost = {}
        for n, r in rows.items():
            clocks = sorted(x[1] for x in r[5:])
            late = sum(b[0] - a[0] > 1 for a, b in zip(r[5:], r[6:]))
            cost[n] = (sum(clocks) / len(clocks) / 1000, clocks[-len(clocks) // 100] / 1000, late)
        return name, ticks, problems, cost, len({x[2] for x in ours if int(x[2], 16)})

    with ThreadPoolExecutor(args.jobs) as plays:
        results = list(plays.map(one, info["plays"]))
    if args.update:
        expected_file.write_text(json.dumps(new, separators=(",", ":")).replace('"marks"', '\n"marks"').replace("},", "},\n") + "\n")
    return results


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("games", nargs="*")
    ap.add_argument("--ticks", type=int, help="play only the first N ticks")
    ap.add_argument("--work", type=Path, help="keep the builds in this folder (must not exist)")
    ap.add_argument("--update", action="store_true", help="write expected.json from the host's results")
    ap.add_argument("--host", action="store_true", help="also run the game on this machine")
    ap.add_argument("--link", action="store_true", help="loomcc links its ROM too, with PVSnesLib's library from its sources")
    ap.add_argument("--pictures", type=int, default=5, help="compare every Nth picture")
    ap.add_argument("--shots", type=int, help="with --work: keep every Nth picture")
    ap.add_argument("-j", dest="jobs", type=int, default=os.cpu_count() or 2)
    args = ap.parse_args()
    if not os.environ.get("PVSNESLIB_HOME"):
        sys.exit("set PVSNESLIB_HOME")
    games = args.games or sorted(p.parent.name for p in HERE.glob("*/game.json"))
    work = args.work or Path(tempfile.mkdtemp(prefix="loomcc-games-"))
    work.mkdir(exist_ok=not args.work)
    failed = False
    print(f"{'':24}{'ticks':>6} {'pictures':>9}  {'816-tcc: mean  1% worst  late':>31}  {'loomcc: mean  1% worst  late':>31}")
    with ThreadPoolExecutor(args.jobs) as pool:
        for g in games:
            try:
                for name, ticks, problems, cost, pictures in check(g, args, work / g, pool):
                    row = "  ".join(f"{m:16.0f} {w:9.0f} {l:5}" for m, w, l in cost.values())
                    print(f"{g + ' ' + name:24}{ticks:6} {pictures:9}  {row}", flush=True)
                    for _, p in problems:
                        failed = True
                        print(f"  FAIL {p}")
            except (Bad, subprocess.TimeoutExpired) as e:
                failed = True
                print(f"{g:24}FAIL {e}", flush=True)
    if args.work or failed:
        print(f"builds: {work}")
    else:
        shutil.rmtree(work)
    sys.exit(failed)


if __name__ == "__main__":
    main()
