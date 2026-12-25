#!/usr/bin/env python3
"""Runs the benchmarks and fails when a variant's results differ from the
others', or when loomcc's code got larger or slower than recorded.

    check.py              compare with baseline.json
    check.py --update     record the present numbers

Bytes and instructions of the code under test, both the same on every
machine. An increase of 1% or more in one benchmark fails; an improvement
only asks for --update. Needs `cargo build --release` and PVSNESLIB_HOME.
"""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASELINE = HERE / "baseline.json"


def main(argv):
    if argv[1:] not in ([], ["--update"]):
        print(__doc__)
        return 2
    if not (Path(os.environ.get("PVSNESLIB_HOME", "/nowhere")) / "devkitsnes").is_dir():
        print("PVSNESLIB_HOME does not name a PVSnesLib folder", file=sys.stderr)
        return 2
    with tempfile.TemporaryDirectory(prefix="loomcc-bench-") as out:
        r = subprocess.run([sys.executable, str(HERE / "run_all.py"), out, "--variants", "tcc,asm,loomcc"],
                           capture_output=True, text=True)
        print(r.stdout, end="")
        if r.returncode:
            print(r.stderr, end="", file=sys.stderr)
            return 1
        rows = json.loads((Path(out) / "summary.json").read_text())
    now = {}
    for name, row in rows.items():
        c = row["loomcc"]
        now[name] = {"bytes": c["code_bytes"] + c["rodata_bytes"], "instructions": c["unit_instructions"] + c["helper_instructions"]}
    if argv[1:] == ["--update"]:
        BASELINE.write_text(json.dumps(now, indent=1) + "\n")
        return 0
    then = json.loads(BASELINE.read_text())
    worse = better = 0
    for name, c in now.items():
        for what, v in c.items():
            old = then.get(name, {}).get(what, v)
            if v != old:
                print(f"{name}: {what} {old} -> {v} ({(v - old) / old:+.1%})")
                worse += v >= old * 1.01
                better += v < old
    if worse:
        print("larger or slower than testbed/harness/baseline.json (if that is worth it: check.py --update)")
    elif better:
        print("better than testbed/harness/baseline.json: record it with check.py --update")
    return 1 if worse else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
