#!/usr/bin/env python3
"""Compares loomcc's assembler and linker with WLA-DX's, byte for byte.

    PVSNESLIB_HOME=... testbed/asm/compare.py statements [--update]
    PVSNESLIB_HOME=... testbed/asm/compare.py roms [GAME...]

statements: every line of crates/asm/tests/statements.txt, assembled by both.
The file says what loomcc makes of it, and what WLA-DX does where that is
something else on purpose; `cargo test` checks the first without WLA-DX.
--update writes the file again from what both do now: read the difference.

roms: links the games in testbed/games as PVSnesLib's makefiles do, then again
with loomcc-asm, which gets PVSnesLib's sources in place of its objects and
puts each section where wlalink put it. The ROMs must be the same, but for the
spaces that fill the title and the checksum over them. Needs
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
STATEMENTS = ROOT / "crates/asm/tests/statements.txt"
ASM = ROOT / "target/release/loomcc-asm"
HOME = Path(os.environ.get("PVSNESLIB_HOME") or sys.exit("set PVSNESLIB_HOME"))
BIN = HOME / "devkitsnes/bin"
# The same as in crates/asm/tests/statements.rs.
BEFORE = """.memorymap
slotsize $8000
defaultslot 0
slot 0 $8000
.endme
.rombanksize $8000
.rombanks 2
.bank 0
{mode}
.section "a" force
"""
AFTER = "\nfar:\n.ends\n"
SHOWN = 32


def assemble(line, mode, work):
    """What each makes of a line: bytes in hexadecimal, or "error"."""
    work.mkdir()
    (work / "t.asm").write_text(BEFORE.format(mode=mode) + line.replace(" | ", "\n") + AFTER)
    (work / "link").write_text("[objects]\nt.obj\n")
    run = lambda *a: subprocess.run([str(x) for x in a], cwd=work, capture_output=True).returncode == 0
    ours = theirs = "error"
    if run(ASM, "t.asm", "-o", "ours.sfc", "--sym", "ours.sym"):
        end = int(re.search(r"^00:(\w+) far$", (work / "ours.sym").read_text(), re.M)[1], 16) - 0x8000
        ours = (work / "ours.sfc").read_bytes()[:end].hex(" ")
    if run(BIN / "wla-65816", "-d", "-s", "-x", "-o", "t.obj", "t.asm") and run(BIN / "wlalink", "link", "t.sfc"):
        theirs = (work / "t.sfc").read_bytes()[:SHOWN].hex(" ")
    return ours, theirs


def statements(update):
    out, wrong, count, mode, jobs = [], 0, 0, "", []
    work = Path(tempfile.mkdtemp(prefix="loomcc-asm-"))
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        for n, line in enumerate(STATEMENTS.read_text().splitlines()):
            if line.startswith("mode "):
                mode = line[5:]
            statement = line.partition(" => ")[0].rstrip() if line and not line.startswith(("mode ", "##")) else None
            jobs.append((line, statement and (statement, pool.submit(assemble, statement, mode, work / str(n)))))
        for line, job in jobs:
            if not job:
                out.append(line)
                continue
            statement, (ours, theirs) = job[0], job[1].result()
            pad = lambda h: h if h == "error" else (h + " 00" * SHOWN).strip()[: SHOWN * 3 - 1]
            new = f"{statement:42} => {ours}"
            if pad(ours) != pad(theirs):
                new += f"  (WLA-DX: {theirs if theirs == 'error' else re.sub('( 00)+$', '', theirs)})"
            out.append(new)
            count += 1
            if new != line and not update:
                wrong += 1
                print(f"the file: {line}\n     now: {new}")
    if update:
        STATEMENTS.write_text("\n".join(out) + "\n")
    shutil.rmtree(work)
    print(f"{count} statements, {wrong} not as {STATEMENTS.name} says")
    return wrong


def library(work, hirom, fastrom):
    """PVSnesLib's sources, set up for a memory map as its makefile does."""
    d = work / f"library-{int(hirom)}{int(fastrom)}"
    if not d.exists():
        shutil.copytree(HOME / "pvsneslib/source", d, ignore=shutil.ignore_patterns("*.obj", "libc_c.asm"))
        subprocess.run(["make", f"HIROM={'1' if hirom else ''}", f"FASTROM={'1' if fastrom else ''}", "reset_comp", "libc_c.asm"],
                       cwd=d, check=True, capture_output=True)
    return d


def rom(game, work):
    sys.path.insert(0, str(ROOT / "testbed/games"))
    import play
    built, _ = play.build(game, work / game, play.RULES)
    d, makefile = work / game, (work / game / "Makefile").read_text()
    on = lambda name: bool(re.search(rf"^{name}\s*[:?]?=\s*1", makefile, re.M))
    objects = [l for l in (d / "linkfile").read_text().split("\n")[1:] if l.strip()]
    own = [re.sub(r"obj$", "asm", o) for o in objects if not os.path.isabs(o)]
    names = [Path(o).stem + ".asm" for o in objects if os.path.isabs(o)]
    subprocess.run([ASM, *own, "-C", library(work, on("HIROM"), on("FASTROM")), *names, "-o", "ours.bin", "--like", built.with_suffix(".symfull").name],
                   cwd=d, check=True)
    a, b = bytearray(built.read_bytes()), bytearray((d / "ours.bin").read_bytes())
    at = 0xFFC0 if on("HIROM") else 0x7FC0
    a[at:at + 21] = a[at:at + 21].replace(b"\0", b" ")
    for r in (a, b):
        r[at + 0x1C:at + 0x20] = bytes(4)
    # wlalink takes a .slowrom in the library for that of a LoROM.
    a[0x7FD5] = b[0x7FD5]
    diff = [k for k in range(min(len(a), len(b))) if a[k] != b[k]]
    print(f"{game}: {len(a)} bytes, " + ("the same" if a == b else f"{len(b)} bytes; {len(diff)} differ, the first at {diff[:4]}"), flush=True)
    return a != b


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("what", choices=["statements", "roms"])
    ap.add_argument("games", nargs="*")
    ap.add_argument("--update", action="store_true")
    args = ap.parse_args()
    if args.what == "statements":
        sys.exit(1 if statements(args.update) else 0)
    games = args.games or sorted(p.parent.name for p in (ROOT / "testbed/games").glob("*/game.json"))
    with tempfile.TemporaryDirectory(prefix="loomcc-asm-") as work:
        sys.exit(1 if sum([rom(g, Path(work)) for g in games]) else 0)


if __name__ == "__main__":
    main()
