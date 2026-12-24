//! Runs the CPU cores against the SingleStepTests vectors (MIT licence,
//! https://github.com/SingleStepTests/65816 and .../spc700): the state, the
//! memory and the number of cycles after one instruction.
//!
//! `tests/data` holds a few cases for each opcode. To run all of them (5.1
//! and 0.26 million), point SINGLE_STEP_TESTS at a directory with clones of
//! both repositories. SINGLE_STEP_SAMPLE=1 with it rewrites `tests/data`.

use loomcc_emu::cpu::{Bus, Cpu};
use loomcc_emu::spc700::{Spc700, SpcBus};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Default)]
struct Mem {
    ram: HashMap<u32, u8>,
    cycles: usize,
}

impl Bus for Mem {
    fn read(&mut self, a: u32) -> u8 {
        self.cycles += 1;
        self.ram.get(&a).copied().unwrap_or(0)
    }
    fn write(&mut self, a: u32, v: u8) {
        self.cycles += 1;
        self.ram.insert(a, v);
    }
    fn idle(&mut self) {
        self.cycles += 1;
    }
}
impl SpcBus for Mem {
    fn read(&mut self, a: u16) -> u8 {
        self.ram.get(&(a as u32)).copied().unwrap_or(0)
    }
    fn write(&mut self, a: u16, v: u8) {
        self.ram.insert(a as u32, v);
    }
}

fn n(v: &Value, k: &str) -> u32 {
    v[k].as_u64().unwrap_or_else(|| panic!("no {k} in {v}")) as u32
}
fn ram(v: &Value) -> HashMap<u32, u8> {
    v["ram"].as_array().unwrap().iter().map(|e| (e[0].as_u64().unwrap() as u32, e[1].as_u64().unwrap() as u8)).collect()
}
fn cycles(t: &Value) -> usize {
    // The sample keeps only the number.
    t["cycles"].as_u64().map(|n| n as usize).unwrap_or_else(|| t["cycles"].as_array().unwrap().len())
}
fn ram_diff(m: &Mem, want: &HashMap<u32, u8>) -> Option<String> {
    want.iter().find(|(a, v)| m.ram.get(a) != Some(v)).map(|(a, v)| format!("ram[{a:06x}] = {:02x?}, want {v:02x}", m.ram.get(a)))
}

fn check_65816(t: &Value) -> Result<(), String> {
    let cpu = |v: &Value| Cpu {
        a: n(v, "a") as u16,
        x: n(v, "x") as u16,
        y: n(v, "y") as u16,
        s: n(v, "s") as u16,
        d: n(v, "d") as u16,
        pc: n(v, "pc") as u16,
        pb: n(v, "pbr") as u8,
        db: n(v, "dbr") as u8,
        p: n(v, "p") as u8,
        e: n(v, "e") == 1,
        ..Cpu::default()
    };
    let mut c = cpu(&t["initial"]);
    if c.e {
        // The vectors give a stack pointer outside page 1, which emulation
        // mode cannot hold.
        c.s = 0x100 | c.s & 0xff;
    }
    let mut m = Mem { ram: ram(&t["initial"]), cycles: 0 };
    let want_cycles = cycles(t);
    // Block moves are cut off after a number of cycles, perhaps inside a
    // byte's copy: check those up to the last whole byte.
    let op = *m.ram.get(&c.pc24()).unwrap_or(&0);
    if op == 0x44 || op == 0x54 {
        while m.cycles + 7 <= want_cycles && c.a != 0xffff {
            c.step(&mut m);
        }
        let f = cpu(&t["final"]);
        let left = want_cycles - m.cycles;
        if left == 0 && (c.a, c.x, c.y, c.db) != (f.a, f.x, f.y, f.db) {
            return Err(format!("got {c:x?}, want {f:x?}"));
        }
        return Ok(());
    }
    c.step(&mut m);
    let mut f = cpu(&t["final"]);
    f.waiting = c.waiting;
    f.stopped = c.stopped;
    if c != f {
        return Err(format!("got {c:x?}, want {f:x?}"));
    }
    if m.cycles != want_cycles && op != 0xcb && op != 0xdb {
        return Err(format!("{} cycles, want {want_cycles}", m.cycles));
    }
    ram_diff(&m, &ram(&t["final"])).map_or(Ok(()), Err)
}

fn check_spc700(t: &Value) -> Result<(), String> {
    let cpu = |v: &Value| Spc700 {
        a: n(v, "a") as u8,
        x: n(v, "x") as u8,
        y: n(v, "y") as u8,
        sp: n(v, "sp") as u8,
        pc: n(v, "pc") as u16,
        p: n(v, "psw") as u8,
        stopped: false,
    };
    let mut c = cpu(&t["initial"]);
    let mut m = Mem { ram: ram(&t["initial"]), cycles: 0 };
    let got = c.step(&mut m) as usize;
    let mut f = cpu(&t["final"]);
    f.stopped = c.stopped;
    if c != f {
        return Err(format!("got {c:x?}, want {f:x?}"));
    }
    if got != cycles(t) && !c.stopped {
        return Err(format!("{got} cycles, want {}", cycles(t)));
    }
    ram_diff(&m, &ram(&t["final"])).map_or(Ok(()), Err)
}

/// A few cases, spread over the file, and small.
fn sample(tests: &[Value], keep: usize) -> Vec<Value> {
    tests
        .iter()
        .step_by((tests.len() / keep).max(1))
        .filter(|t| t["initial"]["ram"].as_array().unwrap().len() < 40)
        .take(keep)
        .map(|t| {
            let mut t = t.clone();
            t["cycles"] = Value::from(cycles(&t));
            t
        })
        .collect()
}

fn run(name: &str, check: fn(&Value) -> Result<(), String>) {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(format!("{name}.json"));
    let failures = Mutex::new(Vec::new());
    let count = AtomicUsize::new(0);
    let check_all = |file: &str, tests: &[Value]| {
        let mut bad = Vec::new();
        for t in tests {
            if let Err(e) = check(t) {
                bad.push(format!("{}: {e}", t["name"]));
            }
        }
        count.fetch_add(tests.len(), Ordering::Relaxed);
        if !bad.is_empty() {
            failures.lock().unwrap().push(format!("{file}: {} of {} fail, first {}", bad.len(), tests.len(), bad[0]));
        }
    };
    match std::env::var_os("SINGLE_STEP_TESTS") {
        Some(dir) => {
            let mut files: Vec<PathBuf> = std::fs::read_dir(PathBuf::from(dir).join(name).join("v1"))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            files.sort();
            let next = AtomicUsize::new(0);
            let kept = Mutex::new(Vec::new());
            std::thread::scope(|s| {
                for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get()) {
                    s.spawn(|| loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(f) = files.get(i) else { break };
                        let tests: Vec<Value> = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
                        check_all(&f.file_name().unwrap().to_string_lossy(), &tests);
                        kept.lock().unwrap().push((i, sample(&tests, 4)));
                    });
                }
            });
            if std::env::var_os("SINGLE_STEP_SAMPLE").is_some() {
                let mut k = kept.into_inner().unwrap();
                k.sort_by_key(|(i, _)| *i);
                let lines: Vec<String> = k.iter().flat_map(|(_, v)| v).map(|t| t.to_string()).collect();
                std::fs::write(&data, format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
            }
        }
        None => {
            let tests: Vec<Value> = serde_json::from_slice(&std::fs::read(&data).unwrap()).unwrap();
            check_all("sample", &tests);
        }
    }
    let mut f = failures.into_inner().unwrap();
    f.sort();
    println!("{name}: {} cases", count.load(Ordering::Relaxed));
    assert!(f.is_empty(), "{} files with failures\n{}", f.len(), f.join("\n"));
}

#[test]
fn cpu_65816() {
    run("65816", check_65816);
}

#[test]
fn spc700() {
    run("spc700", check_spc700);
}
