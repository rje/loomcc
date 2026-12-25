//! Harness ROMs: assemble compiled units beside harness/rom/harness.asm and
//! PVSnesLib's crt0/libc, run the ROM and read the outcome. The emulator is
//! this repository's own (crates/emu), or loom-emulator with --emulator.

use crate::exec;
use crate::tools::Tools;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The macros every ROM build passes to the compiler.
pub const ROM_DEFINES: &[&str] = &["-Dmain=loomcc_test_main", "-Dabort=loomcc_test_abort", "-Dexit=loomcc_test_exit", "-DLOOMCC_TEST_ROM=1"];

const DONE_STATUS: i64 = 0x600d;
const ABORT_STATUS: i64 = 0xdead;
const EXIT_STATUS: i64 = 0xe817;
const CHECK_STATUS: i64 = 0xc4ec;
const OUTPUT_STATUS: i64 = 0x0bad;

/// At most one loom-emulator process at a time, whatever -j is.
static EMULATOR: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// harness/rom/stdio.c compiled once by 816-tcc (every ROM links it).
static STDIO_ASM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn stdio_unit(tools: &Tools, dir: &Path, log: &mut String) -> Result<PathBuf, String> {
    let dst = dir.join("loomcc_stdio.asm");
    let mut cache = STDIO_ASM.lock().unwrap();
    if cache.is_none() {
        let tmp = dir.join("loomcc_stdio_build.asm");
        tcc_compile(tools, &tools.harness_rom.join("stdio.c"), &tmp, &[], dir, log)?;
        *cache = Some(std::fs::read_to_string(&tmp).map_err(|e| e.to_string())?);
    }
    std::fs::write(&dst, cache.as_ref().unwrap()).map_err(|e| e.to_string())?;
    Ok(dst)
}

/// The expected output as data for stdio.c's loomcc_check_output.
fn expected_unit(dir: &Path, expected: Option<&[u8]>) -> Result<PathBuf, String> {
    let bytes = expected.unwrap_or(&[]);
    let mut t = String::from(".include \"hdr.asm\"\n.SECTION \".loomcc_expected\" SUPERFREE\n");
    t.push_str(&format!("loomcc_expected_check: .db {}\n", if expected.is_some() { 1 } else { 0 }));
    t.push_str(&format!("loomcc_expected_len: .dw {}\n", bytes.len()));
    t.push_str("loomcc_expected_out:\n");
    for chunk in bytes.chunks(16) {
        t.push_str(".db ");
        t.push_str(&chunk.iter().map(|b| format!("${:02x}", b)).collect::<Vec<_>>().join(","));
        t.push('\n');
    }
    t.push_str(".db 0\n.ENDS\n");
    let dst = dir.join("loomcc_expected.asm");
    std::fs::write(&dst, t).map_err(|e| e.to_string())?;
    Ok(dst)
}

fn show(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b == b'\n' {
                "\\n".to_string()
            } else if (32..127).contains(&b) {
                (b as char).to_string()
            } else {
                format!("\\x{:02x}", b)
            }
        })
        .collect()
}

pub enum RomOutcome {
    Pass,
    Fail(String),
    /// The harness itself did not work (build or emulator trouble).
    Broken(String),
}

pub fn write_hdr(tools: &Tools, dir: &Path) -> Result<(), String> {
    let pvs = tools.pvsneslib.as_ref().ok_or("no PVSnesLib")?;
    let text = std::fs::read_to_string(pvs.join("devkitsnes/include/hdr.asm.in")).map_err(|e| e.to_string())?;
    let mut text = text;
    for (k, v) in [
        ("HIROMDEF", ""),
        ("FASTROMDEF", ".DEFINE FASTROM 1"),
        ("ROMTITLE", "LOOMCC TESTS"),
        ("CARTRIDGETYPE", "00"),
        ("ROMSIZE", "08"),
        ("SRAMSIZE", "00"),
        ("COUNTRY", "01"),
        ("LICENSEECODE", "00"),
        ("VERSION", "00"),
        ("ROMBANKS", "8"),
        ("ROMBANKSIZE", "8000"),
        ("ROMMODE", "LOROM"),
        ("ROMSPEED", "FASTROM"),
    ] {
        text = text.replace(&format!("@{}@", k), v);
    }
    // Loom's own hdr.asm names the bank its code runs in; its assembly
    // (oam.asm, body.asm, board.asm) opens ROM sections with .BASE LOOM_ROM_BASE.
    // FastROM, as Loom's generated header has it for this mapping.
    text.push_str("\n.IFNDEF LOOM_ROM_BASE\n.DEFINE LOOM_ROM_BASE $80\n.ENDIF\n");
    std::fs::write(dir.join("hdr.asm"), text).map_err(|e| e.to_string())
}

/// 816-tcc + 816-opt: C to a WLA-DX unit.
pub fn tcc_compile(tools: &Tools, c: &Path, out_asm: &Path, flags: &[String], cwd: &Path, log: &mut String) -> Result<(), String> {
    let tcc = tools.tcc.as_ref().ok_or("no 816-tcc")?;
    let opt = tools.tcc_opt.as_ref().ok_or("no 816-opt")?;
    let ps = out_asm.with_extension("ps");
    let mut args: Vec<String> = flags.to_vec();
    args.extend(tools.tcc_includes());
    args.extend(["-F".into(), "-c".into(), c.display().to_string(), "-o".into(), ps.display().to_string()]);
    let o = exec::run(tcc, &args, cwd, Duration::from_secs(180));
    log_cmd(log, &o);
    if !o.ok() {
        return Err(format!("816-tcc failed ({}): {}", o.describe(), first_lines(&o.stderr, 5)));
    }
    let o = exec::run(opt, &["-i".into(), ps.display().to_string(), "-o".into(), out_asm.display().to_string()], cwd, Duration::from_secs(180));
    log_cmd(log, &o);
    if !o.ok() {
        return Err(format!("816-opt failed ({})", o.describe()));
    }
    Ok(())
}

pub fn log_cmd(log: &mut String, o: &exec::Output) {
    log.push_str("$ ");
    log.push_str(&o.cmdline);
    log.push('\n');
    if !o.stdout.trim().is_empty() {
        log.push_str(&first_lines(&o.stdout, 40));
        log.push('\n');
    }
    if !o.stderr.trim().is_empty() {
        log.push_str(&first_lines(&o.stderr, 40));
        log.push('\n');
    }
}

/// The error lines of a tool's output (warnings skipped), else its first lines.
pub fn error_lines(s: &str, n: usize) -> String {
    let errs: Vec<&str> = s.lines().filter(|l| l.contains("error") || l.contains("interpreter:") || l.contains("panicked")).take(n).collect();
    if errs.is_empty() {
        first_lines(s, n)
    } else {
        errs.join("\n")
    }
}

pub fn first_lines(s: &str, n: usize) -> String {
    // Drop tool chatter that is present on every run (816-opt banners,
    // wlalink's bank count and PVSnesLib's duplicate section labels).
    let v: Vec<&str> = s
        .lines()
        .filter(|l| {
            !l.contains("816opt")
                && !l.contains("OBTAIN_ROMBANKS")
                && !(l.contains("_TRY_PUT_LABEL") && (l.contains("\"SECTIONSTART_") || l.contains("\"SECTIONEND_")))
        })
        .take(n)
        .collect();
    v.join("\n")
}

fn read_symbol(sym: &str, name: &str) -> Option<u32> {
    for line in sym.lines() {
        let mut it = line.split_whitespace();
        let (Some(a), Some(n)) = (it.next(), it.next()) else { continue };
        if n == name {
            // (wlalink writes 7e2000, loomcc 7e:2000.)
            return u32::from_str_radix(&a.replace(':', ""), 16).ok();
        }
    }
    None
}

/// The harness's variables after a run.
struct Verdict {
    frames: u64,
    done: i64,
    status: i64,
    result: i64,
    out_len: i64,
    /// The printed bytes from the first difference on.
    window: Vec<u8>,
}

/// Runs the ROM in this repository's emulator. A fault (a write to ROM, a
/// jump into data) fails the test whatever its result.
fn run_builtin(rom: &Path, symbols: [u32; 5], max_frames: u32, fill: u8) -> Result<Result<Verdict, String>, String> {
    let [done, status, result, outlen, diff] = symbols;
    let bytes = std::fs::read(rom).map_err(|e| e.to_string())?;
    let mut s = loomcc_emu::Snes::new(bytes, fill)?;
    s.draw = false;
    // Until crt0 and the harness have run, `done` holds garbage.
    s.run_frame();
    while s.frame < max_frames as u64 && s.peek16(done) != 1 && s.faults.is_empty() {
        s.run_frame();
    }
    if let Some(f) = s.faults.first() {
        return Ok(Err(format!("fault at ${:02x}:{:04x}: {}", f.pc >> 16, f.pc & 0xffff, f.what)));
    }
    Ok(Ok(Verdict {
        frames: s.frame,
        done: s.peek16(done) as i64,
        status: s.peek16(status) as i64,
        result: s.peek16(result) as i16 as i64,
        out_len: s.peek16(outlen) as i64,
        window: (0..16).map(|i| s.peek(diff + i)).collect(),
    }))
}

/// Runs `test.sfc`, which passes, once for each instruction of `main`, with
/// an NMI before that instruction.
pub fn nmi_everywhere(dir: &Path, max_frames: u32, fill: u8) -> RomOutcome {
    let run = || -> Result<RomOutcome, String> {
        let sym = std::fs::read_to_string(dir.join("test.sym")).map_err(|e| e.to_string())?;
        let find = |name: &str| read_symbol(&sym, name).ok_or(format!("{name} missing from test.sym"));
        let (main, done, status, result) = (find("loomcc_test_main")?, find("test_done")?, find("test_status")?, find("test_result")?);
        let rom = std::fs::read(dir.join("test.sfc")).map_err(|e| e.to_string())?;
        let mut s = loomcc_emu::Snes::new(rom, fill)?;
        s.draw = false;
        while s.cpu.pc24() & 0x7f_ffff != main & 0x7f_ffff {
            if s.frame >= max_frames as u64 {
                return Err("main is never reached".into());
            }
            s.step();
        }
        for at in 0..4000 {
            if s.peek16(done) == 1 {
                break;
            }
            let mut t = s.clone();
            t.inject_nmi();
            while t.frame < max_frames as u64 && t.peek16(done) != 1 && t.faults.is_empty() {
                t.step();
            }
            let what = match t.faults.first() {
                Some(f) => f.what.clone(),
                None if t.peek16(done) != 1 => "main does not return".into(),
                None if t.peek16(status) != 0x600d || t.peek16(result) != 0 => {
                    format!("status {}, main returned {}", t.peek16(status), t.peek16(result) as i16)
                }
                None => {
                    // A real NMI's handler runs to its end: a console does
                    // not interrupt it with another.
                    let (sp, nmis) = (s.cpu.s, s.stats.nmis);
                    s.step();
                    while s.stats.nmis != nmis && s.cpu.s < sp && s.peek16(done) != 1 {
                        s.step();
                    }
                    continue;
                }
            };
            let pc = s.cpu.pc24();
            return Ok(RomOutcome::Fail(format!("with an NMI at instruction {at} of main, ${:02x}:{:04x}: {what}", pc >> 16, pc & 0xffff)));
        }
        Ok(RomOutcome::Pass)
    };
    run().unwrap_or_else(RomOutcome::Broken)
}

/// Runs the ROM in loom-emulator.
fn run_external(emu: &Path, dir: &Path, sym: &str, symbols: [u32; 5], max_frames: u32, log: &mut String) -> Result<Verdict, String> {
    let [done, status, result, outlen, diff] = symbols;
    std::fs::write(dir.join("script.json"), format!("[{{\"until\":\"done=1\",\"max\":{}}}]", max_frames)).map_err(|e| e.to_string())?;
    let emu_args: Vec<String> = vec![
        "trace".into(),
        "--rom".into(),
        "test.sfc".into(),
        "--script".into(),
        "script.json".into(),
        "--out".into(),
        "emu".into(),
        "--watches".into(),
        format!(
            "done:{:06x}:2,status:{:06x}:2,result:{:06x}:s2,outlen:{:06x}:2,d0:{:06x}:4,d1:{:06x}:4,d2:{:06x}:4,d3:{:06x}:4",
            done,
            status,
            result,
            outlen,
            diff,
            diff + 4,
            diff + 8,
            diff + 12
        ),
    ];
    // Under background QoS a busy machine can starve MesenCore's own
    // 5-second frame watchdog ("NoFrame", "frame step advanced from 0 to 0",
    // a half-drawn 256x240 frame): retry any MesenCore error, pausing between
    // attempts, before calling the run broken.
    let emu_lock = EMULATOR.lock().unwrap_or_else(|e| e.into_inner());
    let mut o = exec::run(emu, &emu_args, dir, Duration::from_secs(300));
    for attempt in 1..=3 {
        if o.ok() || !o.stderr.contains("MesenCore") {
            break;
        }
        log_cmd(log, &o);
        std::thread::sleep(Duration::from_secs(2 * attempt));
        o = exec::run(emu, &emu_args, dir, Duration::from_secs(300));
    }
    drop(emu_lock);
    log_cmd(log, &o);
    if !o.ok() {
        return Err(format!("loom-emulator failed ({}): {}", o.describe(), first_lines(&o.stderr, 5)));
    }
    if std::env::var_os("LOOMCC_TESTS_DUMP_OUTPUT").is_some() {
        // Authoring aid (scripts/rom-output.py): read the printed output back
        // from WRAM into output.bin, with one watch per 4 bytes.
        if let Some(buf) = read_symbol(sym, "loomcc_out_buf") {
            let watches: Vec<String> = (0..1024u32).map(|i| format!("b{}:{:06x}:4", i, buf + 4 * i)).collect();
            let args: Vec<String> = vec![
                "trace".into(),
                "--rom".into(),
                "test.sfc".into(),
                "--script".into(),
                "script.json".into(),
                "--out".into(),
                "emu-dump".into(),
                "--watches".into(),
                format!("done:{:06x}:2,len:{:06x}:2,{}", done, outlen, watches.join(",")),
            ];
            let d = {
                let _one = EMULATOR.lock().unwrap_or_else(|e| e.into_inner());
                exec::run(emu, &args, dir, Duration::from_secs(300))
            };
            log_cmd(log, &d);
            if let Ok(csv) = std::fs::read_to_string(dir.join("emu-dump/trace.csv")) {
                let last: Vec<i64> = csv.lines().last().unwrap_or("").split(',').skip(2).filter_map(|v| v.parse().ok()).collect();
                if last.len() == 1026 {
                    let len = last[1] as usize;
                    let mut bytes = Vec::new();
                    for w in &last[2..] {
                        bytes.extend_from_slice(&(*w as u32).to_le_bytes());
                    }
                    bytes.truncate(len.min(4096));
                    let _ = std::fs::write(dir.join("output.bin"), bytes);
                }
            }
        }
    }
    let csv = std::fs::read_to_string(dir.join("emu/trace.csv")).map_err(|e| e.to_string())?;
    let last = csv.lines().last().unwrap_or("");
    let cols: Vec<i64> = last.split(',').skip(2).filter_map(|v| v.parse().ok()).collect();
    if cols.len() != 8 {
        return Err(format!("unreadable trace row `{}`", last));
    }
    let mut window = Vec::new();
    for w in &cols[4..8] {
        window.extend_from_slice(&(*w as u32).to_le_bytes());
    }
    let frames = csv.lines().count().saturating_sub(1) as u64;
    Ok(Verdict { frames, done: cols[0], status: cols[1], result: cols[2], out_len: cols[3], window })
}

/// Assembles `units` (WLA-DX sources already in `dir`) with the harness,
/// links and runs the ROM. `fill` is what WRAM holds at power-on.
pub fn link_and_run(tools: &Tools, dir: &Path, units: &[PathBuf], max_frames: u32, expected: Option<&[u8]>, fill: u8, log: &mut String) -> RomOutcome {
    macro_rules! tryb {
        ($e:expr) => {
            match $e {
                Ok(v) => v,
                Err(e) => return RomOutcome::Broken(e.to_string()),
            }
        };
    }
    tryb!(write_hdr(tools, dir));
    tryb!(std::fs::copy(tools.harness_rom.join("harness.asm"), dir.join("loomcc_harness.asm")));
    let wla = tools.wla.as_ref().unwrap();
    let mut objs = Vec::new();
    let mut all: Vec<PathBuf> = vec![dir.join("loomcc_harness.asm")];
    all.push(tryb!(stdio_unit(tools, dir, log)));
    all.push(tryb!(expected_unit(dir, expected)));
    all.extend(units.iter().cloned());
    for u in &all {
        let obj = u.with_extension("obj");
        let o = exec::run(
            wla,
            &["-d".into(), "-s".into(), "-x".into(), "-o".into(), obj.display().to_string(), u.display().to_string()],
            dir,
            Duration::from_secs(180),
        );
        log_cmd(log, &o);
        if !o.ok() {
            // An assembler error in a compiled unit is the compiler's fault.
            let msg = format!("wla-65816 rejected {}: {}", u.file_name().unwrap().to_string_lossy(), first_lines(&o.stderr, 5));
            let ours = u.file_name().is_some_and(|n| n.to_string_lossy().starts_with("loomcc_"));
            return if ours { RomOutcome::Broken(msg) } else { RomOutcome::Fail(msg) };
        }
        objs.push(obj);
    }
    let pvs = tools.pvsneslib.as_ref().unwrap();
    let lib = pvs.join("pvsneslib/lib/LoROM_FastROM");
    let mut linkfile = String::from("[objects]\n");
    for o in &objs {
        linkfile.push_str(&format!("{}\n", o.display()));
    }
    for l in ["crt0_snes.obj", "libc.obj", "libm.obj", "libtcc.obj"] {
        linkfile.push_str(&format!("{}\n", lib.join(l).display()));
    }
    tryb!(std::fs::write(dir.join("linkfile"), linkfile));
    let o = exec::run(
        tools.wlalink.as_ref().unwrap(),
        &["-d".into(), "-s".into(), "-A".into(), "-c".into(), "-L".into(), lib.display().to_string(), "linkfile".into(), "test.sfc".into()],
        dir,
        Duration::from_secs(180),
    );
    log_cmd(log, &o);
    if !o.ok() || !dir.join("test.sfc").exists() {
        return RomOutcome::Fail(format!("wlalink failed: {}", first_lines(&o.stderr, 5)));
    }
    let sym = tryb!(std::fs::read_to_string(dir.join("test.sym")));
    let (Some(done), Some(status), Some(result), Some(outlen), Some(diff)) = (
        read_symbol(&sym, "test_done"),
        read_symbol(&sym, "test_status"),
        read_symbol(&sym, "test_result"),
        read_symbol(&sym, "loomcc_out_len"),
        read_symbol(&sym, "loomcc_diff"),
    ) else {
        return RomOutcome::Broken("harness symbols missing from test.sym".into());
    };
    let v = match &tools.emulator {
        Some(emu) => match run_external(emu, dir, &sym, [done, status, result, outlen, diff], max_frames, log) {
            Ok(v) => v,
            Err(e) => return RomOutcome::Broken(e),
        },
        None => match tryb!(run_builtin(&dir.join("test.sfc"), [done, status, result, outlen, diff], max_frames, fill)) {
            Ok(v) => v,
            Err(fault) => return RomOutcome::Fail(fault),
        },
    };
    judge(v, expected)
}

/// Runs a ROM of mode `own`; and what it printed.
pub fn run_own(dir: &Path, max_frames: u32) -> (RomOutcome, String) {
    let run = || -> Result<(RomOutcome, String), String> {
        let sym = std::fs::read_to_string(dir.join("test.sym")).map_err(|e| e.to_string())?;
        let find = |name: &str| read_symbol(&sym, name).ok_or(format!("{name} missing from test.sym"));
        // A program that prints nothing has no buffer for it.
        let text = find("loomcc_out_len").and_then(|n| Ok((n, find("loomcc_out_buf")?)));
        let mut s = loomcc_emu::Snes::new(std::fs::read(dir.join("test.sfc")).map_err(|e| e.to_string())?, 0x55)?;
        s.draw = false;
        let done = find("test_done")?;
        while s.frame < max_frames as u64 && s.peek16(done) != 1 && s.faults.is_empty() {
            s.run_frame();
        }
        if let Some(f) = s.faults.first() {
            return Ok((RomOutcome::Fail(format!("fault at ${:02x}:{:04x}: {}", f.pc >> 16, f.pc & 0xffff, f.what)), String::new()));
        }
        let word = |name: &str| find(name).map(|a| s.peek16(a));
        let printed: Vec<u8> = text.map_or(vec![], |(n, buf)| (0..s.peek16(n).min(4096) as u32).map(|i| s.peek(buf + i)).collect());
        let v = Verdict {
            frames: s.frame,
            done: s.peek16(done) as i64,
            status: word("test_status")? as i64,
            result: word("test_result")? as i16 as i64,
            out_len: 0,
            window: vec![],
        };
        Ok((judge(v, None), String::from_utf8_lossy(&printed).into_owned()))
    };
    run().unwrap_or_else(|e| (RomOutcome::Broken(e), String::new()))
}

fn judge(v: Verdict, expected: Option<&[u8]>) -> RomOutcome {
    let Verdict { frames, done: d, status: s, result: r, out_len: outlen, window } = v;
    if d != 1 {
        return RomOutcome::Fail(format!("did not finish within {} frames (status {:04x})", frames, s));
    }
    match s {
        DONE_STATUS if r == 0 => RomOutcome::Pass,
        DONE_STATUS => RomOutcome::Fail(format!("main returned {}", r)),
        ABORT_STATUS => RomOutcome::Fail("abort() called".into()),
        EXIT_STATUS if r == 0 => RomOutcome::Pass,
        EXIT_STATUS => RomOutcome::Fail(format!("exit({})", r)),
        CHECK_STATUS => RomOutcome::Fail(format!("CHECK failed at line {}", r)),
        OUTPUT_STATUS => {
            let at = (r as u16) as usize;
            let exp = expected.unwrap_or(&[]);
            let e = &exp[at.min(exp.len())..(at + 16).min(exp.len())];
            let got_len = (outlen as usize).saturating_sub(at).min(16);
            RomOutcome::Fail(format!(
                "output differs at byte {} (printed {} bytes, expected {}): got `{}`, expected `{}`",
                at,
                outlen,
                exp.len(),
                show(&window[..got_len]),
                show(e)
            ))
        }
        other => RomOutcome::Broken(format!("unknown status {:04x}", other)),
    }
}
