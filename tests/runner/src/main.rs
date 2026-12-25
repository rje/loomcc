//! loomcc-tests: runs the loomcc torture suite against a loomcc binary and,
//! optionally, against the reference tools (clang, clang for a 16-bit-int
//! target, 816-tcc). ROMs run in the emulator of crates/emu.
//!
//! See README.md for the command line and the test format.

mod directives;
mod exec;
mod modes;
mod pptok;
mod report;
mod rom;
mod tools;

use directives::Test;
use report::{Outcome, Status};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const USAGE: &str = "\
usage: loomcc-tests [options] [test paths or directories...]

  --loomcc PATH        loomcc binary (default: $LOOMCC, else the workspace's
                       target/release/loomcc, else target/debug/loomcc)
  --tier LIST          tiers to run, comma separated: t1,t2,...,t7 or all (default all)
  --filter TEXT        only tests whose path contains TEXT
  --refs [LIST]        also run the reference tools (default list: the
                       action's defaults; or e.g. clang,tcc,clang16,host,host16,tcc-rom)
  --refs-only          run only the reference tools (validates the suite itself)
  --no-loomcc          same as --refs-only
  --modes LIST         loomcc modes to run: E,syntax,S,ir,rom (default: all that apply)
  --xfail-list FILE    extra expected failures: lines `path [mode] # reason`
  -O0, -O1, -O2, -Os   loomcc's optimisation level (default: each test's own, else loomcc's)
  --whole-program      ROM runs: functions no assembly names are internal (as loomcc_rules has it)
  -j N                 parallel jobs (default 2; one loom-emulator at a time)
  -v                   print every result, not only the unexpected ones
  -vv                  also print command lines and tool output for failures
  --json FILE          write every result as JSON lines
  --work DIR           scratch directory (default $TMPDIR/loomcc-tests-<pid>)
  --keep               keep the scratch directory
  --list               list the tests and their modes, run nothing
  --pvsneslib DIR      PVSnesLib root (816-tcc, wla-65816, crt0)
  --emulator PATH      run ROMs in this loom-emulator, not the built-in emulator
  --llvm-bin DIR       LLVM bin dir with clang and lli (default $LLVM_BIN, else where lli is on PATH,
                       else /opt/homebrew/opt/llvm/bin)
  --clang PATH         host clang (default clang)

exit status: 0 when no result is FAIL, XPASS or UNRESOLVED; 1 otherwise; 2 usage.
";

pub struct Config {
    pub root: PathBuf,
    pub tools: tools::Tools,
    pub run_loomcc: bool,
    pub refs: Option<Vec<String>>,
    pub modes: Option<Vec<String>>,
    pub xfail_list: Vec<(String, Option<String>, String)>,
    pub verbose: u8,
    pub work: PathBuf,
    /// `-O0` to `-O2` for every loomcc run.
    pub opt_level: Option<String>,
    /// ROM runs tell loomcc that it sees the whole program.
    pub whole_program: bool,
}

fn main() {
    // Every loomcc that the tests start checks its IR after each pass.
    std::env::set_var("LOOMCC_CHECK_IR", "1");
    std::process::exit(match real_main() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("loomcc-tests: {}", e);
            2
        }
    })
}

fn repo_root() -> PathBuf {
    // runner/ lives one level below the suite's root (tests/ in loomcc).
    let exe_guess = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    exe_guess.canonicalize().unwrap_or(exe_guess)
}

fn real_main() -> Result<i32, String> {
    let root = repo_root();
    let mut args = std::env::args().skip(1).peekable();
    let mut loomcc: Option<PathBuf> = std::env::var_os("LOOMCC").map(PathBuf::from);
    let mut tiers: Option<Vec<String>> = None;
    let mut filter: Option<String> = None;
    let mut refs: Option<Vec<String>> = None;
    let mut run_loomcc = true;
    let mut modes = None;
    let mut xfail_file = None;
    let mut jobs = 2usize;
    let mut verbose = 0u8;
    let mut json = None;
    let mut work = None;
    let mut opt_level = None;
    let mut whole_program = false;
    let mut keep = false;
    let mut list = false;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut tool_over = tools::Overrides::default();
    while let Some(a) = args.next() {
        let mut val = |name: &str| args.next().ok_or_else(|| format!("{} needs a value", name));
        match a.as_str() {
            "-h" | "--help" => {
                print!("{}", USAGE);
                return Ok(0);
            }
            "--loomcc" => loomcc = Some(val("--loomcc")?.into()),
            "--tier" | "--tiers" => {
                let v = val("--tier")?;
                if v != "all" {
                    tiers = Some(v.split(',').map(|s| s.trim().to_lowercase()).collect());
                }
            }
            "--filter" => filter = Some(val("--filter")?),
            "--refs" => {
                let list = match args.peek() {
                    Some(n) if !n.starts_with('-') && !Path::new(n).exists() => {
                        let n = args.next().unwrap();
                        n.split(',').map(String::from).collect()
                    }
                    _ => Vec::new(),
                };
                refs = Some(list);
            }
            "--refs-only" | "--no-loomcc" => {
                run_loomcc = false;
                if refs.is_none() {
                    refs = Some(Vec::new());
                }
            }
            "--modes" => modes = Some(val("--modes")?.split(',').map(String::from).collect()),
            "--xfail-list" => xfail_file = Some(PathBuf::from(val("--xfail-list")?)),
            "-j" => jobs = val("-j")?.parse().map_err(|_| "-j needs a number")?,
            "--whole-program" => whole_program = true,
            "-O0" | "-O1" | "-O2" | "-Os" => opt_level = Some(a),
            "-v" => verbose = verbose.max(1),
            "-vv" => verbose = 2,
            "--json" => json = Some(PathBuf::from(val("--json")?)),
            "--work" => work = Some(PathBuf::from(val("--work")?)),
            "--keep" => keep = true,
            "--list" => list = true,
            "--pvsneslib" => tool_over.pvsneslib = Some(val("--pvsneslib")?.into()),
            "--emulator" => tool_over.emulator = Some(val("--emulator")?.into()),
            "--llvm-bin" => tool_over.llvm_bin = Some(val("--llvm-bin")?.into()),
            "--clang" => tool_over.clang = Some(val("--clang")?.into()),
            s if s.starts_with("-j") => jobs = s[2..].parse().map_err(|_| "-j needs a number")?,
            s if s.starts_with('-') => return Err(format!("unknown option {}\n{}", s, USAGE)),
            _ => paths.push(a.into()),
        }
    }
    let jobs = jobs.clamp(1, std::thread::available_parallelism().map_or(2, |n| n.get()));
    if loomcc.is_none() {
        // The suite lives in tests/ of the loomcc workspace.
        let debug = root.join("../target/debug/loomcc");
        let release = root.join("../target/release/loomcc");
        let guess = if release.exists() { release } else { debug };
        loomcc = Some(guess.canonicalize().unwrap_or(guess));
    }
    let loomcc = loomcc.unwrap();
    let loomcc = if loomcc.is_relative() { std::env::current_dir().unwrap().join(loomcc) } else { loomcc };

    // Discover tests.
    let tests_dir = root.join("tests");
    let mut files = Vec::new();
    // Listed tests of external suites that are not fetched (reported UNSUPPORTED).
    let mut not_fetched: Vec<(String, String)> = Vec::new();
    if paths.is_empty() {
        walk(&tests_dir, &mut files);
    } else {
        for p in &paths {
            let p = if p.is_relative() { std::env::current_dir().unwrap().join(p) } else { p.clone() };
            if !p.exists() {
                if let Some(listed) = unfetched_suite(&root, &p) {
                    not_fetched.extend(listed);
                    continue;
                }
            }
            let p = p.canonicalize().map_err(|e| format!("{}: {}", p.display(), e))?;
            if p.is_dir() {
                walk(&p, &mut files);
            } else {
                files.push(p);
            }
        }
    }
    files.sort();
    let mut tests: Vec<(String, PathBuf, Result<Test, String>)> = Vec::new();
    for f in files {
        // Ids are relative to tests/ (tier = first component); external
        // suites under external/fetched/<suite>/ get the tier `ext-<suite>`.
        let id = match f.strip_prefix(&tests_dir) {
            Ok(rel) => rel.to_string_lossy().into_owned(),
            Err(_) => match f.strip_prefix(root.join("external/fetched")) {
                Ok(rel) => format!("ext-{}", rel.to_string_lossy()),
                Err(_) => f.to_string_lossy().into_owned(),
            },
        };
        let tier = tier_of(&id);
        if let Some(ts) = &tiers {
            if !ts.iter().any(|t| tier.starts_with(t.as_str())) {
                continue;
            }
        }
        if let Some(flt) = &filter {
            if !id.contains(flt.as_str()) {
                continue;
            }
        }
        let text = match std::fs::read(&f) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) => {
                tests.push((id, f, Err(e.to_string())));
                continue;
            }
        };
        match directives::parse(&f, &text) {
            Ok(Some(t)) => tests.push((id, f, Ok(t))),
            Ok(None) => {}
            Err(e) => tests.push((id, f, Err(e))),
        }
    }

    let mut unfetched_jobs = Vec::new();
    for (id, why) in not_fetched {
        let tier = tier_of(&id);
        if tiers.as_ref().is_none_or(|ts| ts.iter().any(|t| tier.starts_with(t.as_str()))) && filter.as_ref().is_none_or(|f| id.contains(f.as_str())) {
            unfetched_jobs.push(modes::Job::not_fetched(id, why));
        }
    }

    let work = work.unwrap_or_else(|| std::env::temp_dir().join(format!("loomcc-tests-{}", std::process::id())));
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {}", work.display(), e))?;
    let work = work.canonicalize().unwrap();
    let xfail_list = match &xfail_file {
        Some(p) => parse_xfail_list(p)?,
        None => Vec::new(),
    };
    let tools = tools::Tools::discover(&root, loomcc, tool_over);
    let cfg = Arc::new(Config { root: root.clone(), tools, run_loomcc, refs, modes, xfail_list, verbose, work: work.clone(), opt_level, whole_program });

    // Plan the jobs: one per (test, mode).
    let mut jobs_list: Vec<modes::Job> = Vec::new();
    for (i, (id, path, t)) in tests.iter().enumerate() {
        match t {
            Err(e) => jobs_list.push(modes::Job::broken(i, id.clone(), e.clone())),
            Ok(t) => jobs_list.extend(modes::plan(i, id, path, t, &cfg)),
        }
    }
    jobs_list.extend(unfetched_jobs);
    if list {
        for j in &jobs_list {
            println!("{} [{}]", j.id, j.mode);
        }
        return Ok(0);
    }

    // Probe which loomcc modes work at all.
    if cfg.run_loomcc {
        let needed: Vec<&str> = {
            let mut v: Vec<&str> = jobs_list.iter().filter(|j| !j.is_ref()).map(|j| j.mode.as_str()).collect();
            v.sort();
            v.dedup();
            v
        };
        let probes = modes::probe_loomcc(&cfg, &needed);
        let line: Vec<String> = probes.iter().map(|(m, ok)| format!("{} {}", m, if *ok { "yes" } else { "no" })).collect();
        // The binary under test changes while the other agent works: say
        // which build this run saw.
        let built = std::fs::metadata(&cfg.tools.loomcc)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| format!(" (built {} UTC)", utc(d.as_secs())))
            .unwrap_or_default();
        println!("loomcc: {}{}", cfg.tools.loomcc.display(), built);
        println!("loomcc modes: {}", if line.is_empty() { "none needed".into() } else { line.join(", ") });
        modes::set_probes(probes);
    }
    println!("reference tools: {}", cfg.tools.describe());

    let total = jobs_list.len();
    let queue = Arc::new(Mutex::new(jobs_list.into_iter().rev().collect::<Vec<_>>()));
    let results: Arc<Mutex<Vec<Outcome>>> = Arc::new(Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for _ in 0..jobs {
        let q = queue.clone();
        let r = results.clone();
        let cfg = cfg.clone();
        handles.push(std::thread::spawn(move || loop {
            let job = { q.lock().unwrap().pop() };
            let Some(job) = job else { break };
            let out = modes::execute(&job, &cfg);
            report::print_live(&out, cfg.verbose);
            r.lock().unwrap().push(out);
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let mut results = Arc::try_unwrap(results).map_err(|_| "threads")?.into_inner().unwrap();
    results.sort_by_key(|a| (a.tier.clone(), a.id.clone(), a.mode.clone()));
    if let Some(j) = json {
        report::write_json(&j, &results).map_err(|e| format!("{}: {}", j.display(), e))?;
    }
    let bad = report::summary(&results, total);
    if !keep {
        let _ = std::fs::remove_dir_all(&work);
    } else {
        println!("scratch kept in {}", work.display());
    }
    Ok(if bad { 1 } else { 0 })
}

/// A wrapper directory under external/fetched/ that does not exist: the
/// suite is not fetched. Returns (test id, reason) for every test its
/// committed list names, or None if the path is not such a directory.
fn unfetched_suite(root: &Path, p: &Path) -> Option<Vec<(String, String)>> {
    // Neither p nor fetched/ need exist, so normalise p lexically.
    let mut abs = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                abs.pop();
            }
            c => abs.push(c),
        }
    }
    let rel = abs.strip_prefix(root.join("external/fetched")).ok()?.to_path_buf();
    let dir = rel.components().next()?.as_os_str().to_str()?.to_string();
    let (list, fetch) = match dir.as_str() {
        "gcc-wrapped" => ("gcc-torture-execute", "gcc-torture; external/classify-gcc-torture.py"),
        "gcc-compile-wrapped" => ("gcc-torture-compile", "gcc-torture; external/classify-gcc-compile.py"),
        "gcc-cpp-wrapped" => ("gcc-dg-cpp", "gcc-torture; external/wrap-gcc-cpp.py"),
        "gcc-dg-errors-wrapped" => ("gcc-dg-errors", "gcc-dg; external/wrap-gcc-dg-errors.py"),
        d => {
            let suite = d.strip_prefix("wrapped-")?;
            let text = std::fs::read_to_string(root.join(format!("external/{}.list", suite))).ok()?;
            return Some(listed(
                &dir,
                &text,
                &format!("not fetched: external/fetch.sh {}, then external/wrap-suite.py --from-list {}", fetch_name(suite), suite),
            ));
        }
    };
    let text = std::fs::read_to_string(root.join(format!("external/{}.list", list))).ok()?;
    Some(listed(&dir, &text, &format!("not fetched: external/fetch.sh {}", fetch)))
}

fn fetch_name(suite: &str) -> &str {
    if suite.starts_with("llvm-") {
        "llvm-singlesource"
    } else {
        suite
    }
}

fn listed(dir: &str, text: &str, why: &str) -> Vec<(String, String)> {
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|n| (format!("ext-{}/{}", dir, n), why.to_string())).collect()
}

pub fn tier_of(id: &str) -> String {
    id.split('/').next().unwrap_or("").to_string()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "c") {
            out.push(p);
        }
    }
}

fn parse_xfail_list(p: &Path) -> Result<Vec<(String, Option<String>, String)>, String> {
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {}", p.display(), e))?;
    let mut v = Vec::new();
    for line in text.lines() {
        let (body, reason) = line.split_once('#').unwrap_or((line, ""));
        let mut it = body.split_whitespace();
        let Some(path) = it.next() else { continue };
        let mode = it.next().map(String::from);
        v.push((path.to_string(), mode, reason.trim().to_string()));
    }
    Ok(v)
}

pub type Counts = BTreeMap<Status, usize>;

/// `YYYY-MM-DD HH:MM` for a Unix time (UTC), without a date library.
fn utc(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, m, d, rem / 3600, rem % 3600 / 60)
}
