#!/usr/bin/env python3
"""Random macros, expanded by loomcc, gcc and clang (all with -E).

    tests/t7-random/pp.py --seeds 1-500 [--loomcc PATH] [--keep DIR]

The macros call, defer, paste and stringize each other and use __VA_OPT__.
Many programs are invalid (a paste that makes no token, a wrong number of
arguments), and the references may differ; neither counts. Fails when gcc and
clang accept a program and agree on its tokens and loomcc gives others.
"""
import argparse
import collections
import os
import random
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
NAMES = "ABCDEFG"
# kind: signature, parameters usable in the body, numbers of arguments
KINDS = {
    "object": ("", [], [0]),
    "none": ("()", [], [0]),
    "one": ("(p)", ["p"], [1]),
    "two": ("(p,q)", ["p", "q"], [2]),
    "var": ("(...)", ["__VA_ARGS__"], [0, 1, 2, 3]),
    "one-var": ("(p,...)", ["p", "__VA_ARGS__"], [2, 3]),
}
HEAD = """#define EMPTY
#define EMP()
#define DEFER(x) x EMP()
#define EXP(...) __VA_ARGS__
#define CAT(a,b) a##b
#define CAT2(a,b) CAT(a,b)
"""


def program(seed):
    r = random.Random(seed)
    kind = {n: r.choice(list(KINDS)) for n in NAMES}

    def args(n, depth, params):
        return ", ".join(body(depth + 1, params) for _ in range(r.choice(KINDS[kind[n]][2])))

    def atom(depth, params):
        q = r.random()
        n = r.choice(NAMES)
        if depth < 3 and q < 0.4:
            return n if kind[n] == "object" or r.random() < 0.15 else f"{n}{r.choice(['', '', ' '])}({args(n, depth, params)})"
        if params and q < 0.7:
            return r.choice(params)
        if depth < 3 and q < 0.76:
            return f"DEFER({n})({args(n, depth, params)})"
        if depth < 3 and q < 0.80:
            return f"EXP({body(depth + 1, params)})"
        if depth < 3 and q < 0.84:
            return f"CAT2({n},EMPTY)"
        return r.choice(["EMPTY", "EMP()"]) if q < 0.88 else r.choice("1xy7")

    def body(depth, params):
        return " ".join(atom(depth, params) for _ in range(r.randint(0 if depth else 1, 3)))

    def replacement(params):
        parts = []
        for _ in range(r.randint(0, 4)):
            q = r.random()
            if q < 0.06 and params:
                parts.append(f"{r.choice(params)} ## {r.choice(params + ['A', 'B', 'z', '1'])}")
            elif q < 0.12 and params:
                parts.append("#" + r.choice(params))
            elif q < 0.30 and "__VA_ARGS__" in params:
                opt = f"__VA_OPT__({body(1, params)})"
                parts.append(r.choice([opt, opt, "#" + opt, opt + " ## q", "w ## " + opt]))
            else:
                parts.append(atom(0, params))
        return " ".join(parts)

    out = HEAD + "".join(f"#define {n}{KINDS[kind[n]][0]} {replacement(KINDS[kind[n]][1])}\n" for n in NAMES)
    for _ in range(6):
        out += "@ " + r.choice(["EXP(%s)", "%s", "EXP(EXP(%s))"]) % body(0, []) + "\n"
    return out


def expand(cmd, src):
    """(exit status, tokens); a few programs grow without bound."""
    r = subprocess.run(["prlimit", "--as=4000000000", *cmd, src], capture_output=True, text=True, timeout=1)
    text = "\n".join(line for line in r.stdout.splitlines() if not line.startswith("#"))
    return r.returncode, re.findall(r'"(?:\\.|[^"\\])*"|\w+|[^\s\w]', text)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--seeds", default="1-500")
    ap.add_argument("--loomcc", default=os.environ.get("LOOMCC", ROOT / "target/release/loomcc"))
    ap.add_argument("--keep", default=None, help="write the programs that differ here")
    a = ap.parse_args()
    first, _, last = a.seeds.partition("-")

    def check(seed, d):
        src = Path(d) / f"pp-{seed}.c"
        src.write_text(program(seed))
        try:
            gcc = expand(["gcc", "-E", "-P", "-std=c2x", "-w"], src)
            clang = expand(["clang", "-E", "-P", "-std=c2x", "-w"], src)
            if gcc[0] or clang[0]:
                return seed, "invalid"
            if gcc[1] != clang[1]:
                return seed, "references differ"
            return seed, "same" if expand([a.loomcc, "-E"], src)[1] == gcc[1] else "DIFFERENT"
        except subprocess.TimeoutExpired:
            return seed, "too large"
        finally:
            src.unlink()

    with tempfile.TemporaryDirectory() as d, ThreadPoolExecutor(os.cpu_count() or 2) as pool:
        results = list(pool.map(lambda s: check(s, d), range(int(first), int(last or first) + 1)))
    print(", ".join(f"{n} {what}" for what, n in collections.Counter(w for _, w in results).most_common()))
    bad = [seed for seed, what in results if what == "DIFFERENT"]
    for seed in bad:
        print(f"seed {seed}: loomcc's tokens differ")
        if a.keep:
            Path(a.keep).mkdir(parents=True, exist_ok=True)
            (Path(a.keep) / f"pp-{seed}.c").write_text(program(seed))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
