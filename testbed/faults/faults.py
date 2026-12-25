#!/usr/bin/env python3
"""Plants faults in the compiler and looks whether the tests notice.

    PVSNESLIB_HOME=... testbed/faults/faults.py [--work DIR] [--files F,...]
                       [--tests PATH,...] [--each N] [--only ID,...] [-j N]

An optimisation is right because of its conditions: "and the address is not
taken", "and no call is between". Each fault forgets one: the copy of the
source in DIR has `&& cond` as `&& forget(7, cond)`, which is true when
LOOMCC_FAULT=7. So one build holds all faults.

1. All tests are compiled once without a fault. A condition that was never
   false there is reported as "never false": nothing tests that it is needed.
2. For every other condition, N of the tests in which it was false are run
   without it. "Noticed" is a wrong result, a failed check or a crash;
   "not noticed" is either a condition that only avoids slow code, or a
   missing test.

The result is a list to read, not a pass or fail.
"""
import argparse
import os
import random
import re
import shutil
import signal
import subprocess
import sys
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FILES = [f"crates/opt/src/{n}.rs" for n in
         ("bits", "bytes", "copy", "dce", "late", "licm", "memory", "reuse", "split", "widen")] + ["crates/w65816/src/tidy.rs"]
OPEN, CLOSE = "([{", ")]}"

FORGET = '''
/// Fault injection (testbed/faults): `cond`, or true if this is the fault.
pub(crate) fn forget(id: u32, cond: bool) -> bool {
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};
    static FAULT: OnceLock<u32> = OnceLock::new();
    static LOG: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    static SEEN: Mutex<std::collections::BTreeSet<u32>> = Mutex::new(std::collections::BTreeSet::new());
    if cond {
        return true;
    }
    if let Some(dir) = LOG.get_or_init(|| std::env::var_os("LOOMCC_FAULT_LOG").map(Into::into)) {
        if SEEN.lock().unwrap().insert(id) {
            let args: Vec<String> = std::env::args().filter(|a| a.ends_with(".c")).collect();
            let f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(id.to_string()));
            let _ = f.unwrap().write_all(format!("{}\\n", args.join(" ")).as_bytes());
        }
    }
    *FAULT.get_or_init(|| std::env::var("LOOMCC_FAULT").ok().and_then(|v| v.parse().ok()).unwrap_or(0)) == id
}
'''


def blank(text):
    """The source with comments, strings and characters blanked out."""
    pattern = r'//[^\n]*|"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])\''
    return re.sub(pattern, lambda m: re.sub(r"[^\n]", " " if m[0][0] == "/" else "_", m[0]), text)


def end_of(text, k):
    """Where the condition that starts at k ends."""
    depth = 0
    while k < len(text):
        c = text[k]
        if depth == 0 and (c in CLOSE + ",;{" or text.startswith(("&&", "||", "=>"), k)):
            return k
        depth += (c in OPEN) - (c in CLOSE)
        k += 1
    return k


def plant(text, first):
    """The source with its conditions wrapped; [(id, line, condition)]."""
    code = blank(text)
    stop = code.find("#[cfg(test)]")
    found = []
    starts = [m.end() for m in re.finditer(r"&&\s+", code)]
    # The first of a chain, and a match arm's guard.
    starts += [m.end() for m in re.finditer(r"\bif\s+(?!let\b)", code)]
    for k in sorted(set(starts)):
        if (stop >= 0 and k > stop) or code.startswith(("let ", "match "), k):
            continue
        end = end_of(code, k)
        if end >= len(code) or not code[k:end].strip():
            continue
        # A plain `if c {` chooses between two ways and is no safeguard.
        if code[end] == "{" and not code[:k].rstrip().endswith("&&"):
            continue
        # `a && b || c` in one: leave the first operands of `||` alone.
        if re.search(r"\b(const|static)\b[^;]*$", code[:k].rsplit("\n", 1)[-1]):
            continue
        found.append((k, len(code[:end].rstrip())))
    faults, out, at = [], [], 0
    for n, (k, end) in enumerate(found):
        if k < at:  # inside a condition that is wrapped already
            continue
        out += [text[at:k], f"crate::forget({first + len(faults)}, ", text[k:end], ")"]
        faults.append((first + len(faults), text.count("\n", 0, k) + 1, " ".join(text[k:end].split())))
        at = end
    return "".join(out) + text[at:], faults


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--work", type=Path, default=ROOT / "target" / "faults")
    p.add_argument("--files", default=",".join(FILES))
    p.add_argument("--tests", default="tests/tests/t4-exec,tests/tests/t5-snes")
    p.add_argument("--each", type=int, default=12, help="tests to run for a fault")
    p.add_argument("--only", help="these faults only")
    p.add_argument("-j", type=int, default=os.cpu_count() or 1)
    a = p.parse_args()
    src = a.work / "src"
    if src.exists():
        shutil.rmtree(src)
    shutil.copytree(ROOT, src, ignore=shutil.ignore_patterns("target", ".git", "__pycache__"))
    faults, where = [], {}
    for f in a.files.split(","):
        text, new = plant((src / f).read_text(), len(faults) + 1)
        (src / f).write_text(text)
        faults += new
        where.update({i: f"{Path(f).name}:{line}: {cond}" for i, line, cond in new})
    for crate in {str(Path(f).parent) for f in a.files.split(",")}:
        lib = src / crate / "lib.rs"
        lib.write_text(lib.read_text() + FORGET)
    r = subprocess.run(["cargo", "build", "--release", "--target-dir", str(a.work / "target")], cwd=src,
                       env={**os.environ, "RUSTFLAGS": "-Awarnings"}, capture_output=True, text=True)
    if r.returncode:
        print(r.stderr, file=sys.stderr)
        return 1
    runner = a.work / "target" / "release" / "loomcc-tests"

    def run(tests, jobs, limit, **env):
        command = [runner, "--loomcc", runner.with_name("loomcc"), "-O2", "--modes", "rom", "-j", str(jobs), *tests]
        r = subprocess.Popen(command, cwd=src, env={**os.environ, **env}, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                             text=True, start_new_session=True)
        try:
            out = r.communicate(timeout=limit)[0]
        except subprocess.TimeoutExpired:
            # Without a condition an optimisation may never end.
            os.killpg(r.pid, signal.SIGKILL)
            r.communicate()
            return False
        return all(f" 0 {bad}" in out for bad in ("FAIL", "UNSUPPORTED", "UNRESOLVED"))

    log = a.work / "log"
    if log.exists():
        shutil.rmtree(log)
    log.mkdir()
    if not run(a.tests.split(","), a.j, 1200, LOOMCC_FAULT_LOG=str(log)):
        print("the tests fail without a fault", file=sys.stderr)
        return 1
    named = defaultdict(set)
    for t in a.tests.split(","):
        for f in (src / t).rglob("*.c") if (src / t).is_dir() else [src / t]:
            named[f.name].add(str(f))
    hit = defaultdict(set)
    for f in log.iterdir():
        for name in f.read_text().split():
            hit[int(f.name)] |= named[Path(name).name]
    ids = [int(i) for i in a.only.split(",")] if a.only else [i for i, _, _ in faults]

    def judge(i):
        if not hit[i]:
            return i, "never false", 0
        tests = sorted(hit[i])
        random.Random(i).shuffle(tests)
        ok = run(tests[: a.each], 1, 20 + 2 * a.each, LOOMCC_FAULT=str(i))
        return i, "not noticed" if ok else "noticed", len(tests)

    count = Counter()
    with ThreadPoolExecutor(a.j) as pool:
        for i, what, n in pool.map(judge, ids):
            count[what] += 1
            if what != "noticed":
                print(f"{i:4} {what:12} {n:4} {where[i]}", flush=True)
    print(", ".join(f"{n} {what}" for what, n in sorted(count.items())))
    return 0


if __name__ == "__main__":
    sys.exit(main())
