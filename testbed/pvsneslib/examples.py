#!/usr/bin/env python3
"""Builds every example of a PVSnesLib release with 816-tcc and with loomcc
(pvsneslib/loomcc_rules), runs both ROMs in loomcc-emu with the same button
presses, and compares what they show.

    PVSNESLIB_HOME=... testbed/pvsneslib/examples.py [--only TEXT] [--work DIR] [-j N]

An example passes when both builds end on the same picture and loomcc's has no
fault that 816-tcc's lacks, or when, with one button held, both show the same
pictures in the same order, one build ahead of the other. Pictures on the way there may differ: loomcc's
code is faster, so some animations are a frame ahead. (With PVSnesLib 4.6.0,
graphics/Sprites/DynamicEngineSprite stays a frame ahead for good and fails.) Needs
`cargo build --release` first.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RULES = ROOT / "pvsneslib/loomcc_rules"
LOOMCC = ROOT / "target/release/loomcc"
EMU = ROOT / "target/release/loomcc-emu"
PAD = ("100=start,110=,130=a,140=,160=right,220=,230=b,240=,250=down,300=,"
       "310=left+b,340=,350=up,380=,400=right+a,480=")
FRAMES, STEP = 600, 25


def make(folder, link=False):
    env = dict(os.environ, LOOMCC=str(LOOMCC), LOOMCC_LINK=str(int(link)))
    r = subprocess.run(["make"], cwd=folder, env=env, capture_output=True, text=True, errors="replace")
    roms = list(folder.glob("*.sfc"))
    logs = "".join(p.read_text(errors="replace") for p in folder.glob("*.log"))
    if r.returncode or not roms:
        errors = [l for l in (r.stdout + r.stderr + logs).splitlines() if re.search(r"error|ERROR|Unresolved|\*\*\*", l)]
        return None, " / ".join(errors[:3])[:400] or "make failed"
    return roms[0], ""


def run(rom, shots):
    shots.mkdir()
    # PVSnesLib's own variables rely on RAM that is zero at power-on.
    r = subprocess.run(
        [EMU, "run", rom, "--fill", "0", "--frames", str(FRAMES), "--pad", PAD, "--shots", f"{shots}@{STEP}", "--allow-faults"],
        capture_output=True, text=True)
    frames = [p.read_bytes() for p in sorted(shots.iterdir())]
    # The address differs between builds; the kind of fault should not.
    faults = {re.sub(r"\$[0-9a-f:]+", "$", l) for l in r.stderr.splitlines()}
    return frames, faults


def sequence(rom, pad):
    """The pictures it shows, each once however long it stays."""
    out = subprocess.run([EMU, "run", rom, "--frames", str(FRAMES), "--hash", "--pad", pad], capture_output=True, text=True).stdout
    seen = [l.split()[2] for l in out.splitlines() if l.startswith("frame ")]
    return [h for i, h in enumerate(seen) if i == 0 or h != seen[i - 1]]


def only_ahead(a, b):
    """Whether two ROMs differ in when they show a picture and no more."""
    for pad in ("60=right", "60=down"):
        x, y = sequence(a, pad), sequence(b, pad)
        n = min(len(x), len(y))
        if n < 10 * (pad == "60=right") or x[:n] != y[:n]:
            return False
    return True


def check(source, work, link):
    """One example: (status, detail)."""
    tcc, ours = work / "tcc", work / "loomcc"
    shutil.copytree(source, tcc)
    for stale in tcc.glob("*.sfc"):
        stale.unlink()
    rom_a, why = make(tcc)
    if not rom_a:
        return "SKIP", f"816-tcc: {why}"
    # gfx4snes does not always write the same file twice: keep the converted
    # graphics of the first build.
    shutil.copytree(tcc, ours, copy_function=shutil.copy2)
    for p in [*ours.rglob("*.obj"), *ours.glob("*.sfc"), *ours.glob("*.log")]:
        p.unlink()
    makefile = ours / "Makefile"
    text = makefile.read_text(errors="surrogateescape")
    text = re.sub(r"(?m)^include .*snes_rules.*$", f"include {RULES}", text)
    makefile.write_text(text, errors="surrogateescape")
    rom_b, why = make(ours, link)
    if not rom_b:
        return "FAIL", f"loomcc: {why}"
    a, faults_a = run(rom_a, work / "shots-tcc")
    b, faults_b = run(rom_b, work / "shots-loomcc")
    same = sum(x == y for x, y in zip(a, b))
    if faults_b - faults_a:
        return "FAIL", "; ".join(sorted(faults_b - faults_a))[:300]
    if a[-1] != b[-1] and only_ahead(rom_a, rom_b):
        return "PASS", f"the same pictures, at other times ({same}/{len(a)} the same)"
    if a[-1] != b[-1]:
        return "FAIL", f"ends on another picture ({same}/{len(a)} the same): {work}/shots-*"
    return "PASS", f"{same}/{len(a)} pictures the same"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--only", default="", help="examples whose path contains TEXT")
    ap.add_argument("--work", type=Path, help="keep the builds in this folder (must not exist)")
    ap.add_argument("--link", action="store_true", help="loomcc links too, with PVSnesLib's library from its sources")
    ap.add_argument("-j", type=int, default=os.cpu_count() or 2)
    args = ap.parse_args()
    home = os.environ.get("PVSNESLIB_HOME")
    if not home:
        sys.exit("set PVSNESLIB_HOME")
    examples = Path(home) / "snes-examples"
    found = sorted(m.parent for m in examples.rglob("Makefile") if "snes_rules" in m.read_text(errors="replace"))
    found = [d for d in found if args.only in str(d.relative_to(examples))]
    work = args.work or Path(tempfile.mkdtemp(prefix="loomcc-examples-"))
    work.mkdir(exist_ok=not args.work)

    def one(d):
        name = str(d.relative_to(examples))
        folder = work / name.replace("/", "_")
        folder.mkdir()
        try:
            return name, *check(d, folder, args.link)
        except Exception as e:  # one broken example must not hide the others
            return name, "FAIL", repr(e)

    counts = {}
    with ThreadPoolExecutor(args.j) as pool:
        for name, status, detail in pool.map(one, found):
            counts[status] = counts.get(status, 0) + 1
            print(f"{status} {name}: {detail}", flush=True)
    print(f"{len(found)} examples: " + ", ".join(f"{n} {s}" for s, n in sorted(counts.items())))
    failed = counts.get("FAIL", 0) or not found
    if not args.work and not failed:
        shutil.rmtree(work)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
