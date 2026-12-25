//! `loomcc-emu`: runs a SNES ROM without a window.

use loomcc_emu::ppu::WIDTH;
use loomcc_emu::profile::Profile;
use loomcc_emu::{Mouse, Snes};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
loomcc-emu: runs a SNES ROM without a window

  loomcc-emu run ROM [options]
      --frames N           stop after N frames (default 600)
      --until ADDR=VALUE   stop when the 16-bit word at ADDR (hex) is VALUE
                           (hex); not reaching it is an error
      --watch ADDR[,...]   print the words at these addresses at the end
      --pad SCRIPT         joypad 1: FRAME=BUTTONS[,...], e.g. 60=A,90=,120=Right+B
      --pad2 SCRIPT        joypad 2
      --mouse SCRIPT       a mouse in place of joypad 1, moved so far in each frame:
                           FRAME=RIGHT:DOWN[:L][:R][,...], e.g. 60=3:-1,90=0:0:L
      --ppm FILE           write the last frame as an image
      --wav FILE           write the sound
      --fill BYTE          what RAM holds at power-on (hex, default 55: a program
                           that needs it to be zero would fail on a console)
      --shots DIR@N        write every Nth frame as DIR/NNNNN.ppm
      --vram FILE          write video memory at the end (64 KB)
      --hash               print a hash of every different frame
      --stats              print instructions, clocks, interrupts and DMA
      --profile SYM        print which functions take the time, and, in a program
                           compiled with loomcc -g, which lines of C. SYM is the
                           .sym file that wlalink writes beside the ROM
      --profile-from N     leave out the first N frames
      --source DIR[,...]   where the C files are, to show the text of the lines
      --rows N             how many functions and lines (default 25)
      --allow-faults       faults (a write to ROM, BRK, running data) are
                           printed but do not make the exit status 1

  loomcc-emu ticks ROM --clock ADDR --ticks N [options]
      Compares builds of one game by the game's own time: it has a 16-bit
      counter at ADDR, which it adds one to as the last thing in each tick.
      Prints a line for each tick: its number, the frame it ended in, the
      master clocks it worked (waiting for an interrupt left out), a hash of the
      first picture that shows it and the CRC-32 of each region of --state. A last
      line says how many writes to video memory came too late for vertical
      blanking, and where the first was, if any did.
      --state ADDR:SIZE[,...]  memory to hash (hex address, decimal size)
      --pad SCRIPT         as for run, but TICK=BUTTONS
      --pictures N         only the pictures of every Nth tick (0 for the others)
      --dump TICK[,...]    also print the bytes of each region after these ticks
      --shots DIR@N        write the picture of every Nth tick as DIR/NNNNN.ppm
      --frames N           give up after N frames (default: 8 for each tick)
      --costs FILE         write how often the instruction at each address ran
                           and the master clocks it took, all ticks together
      --fill BYTE          as for run (default 0)

  loomcc-emu trace --rom ROM --script FILE --out DIR --watches NAME:ADDR:SIZE[,...]
                   [--profile SYM --profile-from FRAME --profile-to FRAME]
      loom-emulator's `trace` command (RAM starts out zero): a row of watched values for each
      frame in DIR/trace.csv, instructions per label in DIR/profile.txt.
      The script is a JSON list of {\"until\": \"name=value\", \"max\": N}
      and {\"frames\": N, \"buttons\": [...]} steps.
";

const BUTTONS: [(&str, u16); 12] =
    [("b", 15), ("y", 14), ("select", 13), ("start", 12), ("up", 11), ("down", 10), ("left", 9), ("right", 8), ("a", 7), ("x", 6), ("l", 5), ("r", 4)];

fn buttons<'a>(names: impl Iterator<Item = &'a str>) -> Result<u16, String> {
    let mut v = 0;
    for n in names.filter(|n| !n.is_empty()) {
        let l = n.to_lowercase();
        v |= 1 << BUTTONS.iter().find(|(b, _)| *b == l).ok_or_else(|| format!("unknown button `{n}`"))?.1;
    }
    Ok(v)
}

fn hex(s: &str) -> Result<u32, String> {
    u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches('$'), 16).map_err(|_| format!("`{s}` is not a hexadecimal number"))
}

/// WRAM starts out filled with `fill`.
fn load(p: &Path, fill: u8) -> Result<Snes, String> {
    let rom = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    Snes::new(rom, fill)
}

/// Arguments as `--name value` pairs, flags and positionals.
struct Args {
    values: HashMap<String, String>,
    rest: Vec<String>,
}

impl Args {
    fn parse(args: &[String], valued: &[&str], flags: &[&str]) -> Result<Args, String> {
        let mut a = Args { values: HashMap::new(), rest: Vec::new() };
        let mut it = args.iter();
        while let Some(x) = it.next() {
            match x.strip_prefix("--") {
                Some(n) if valued.contains(&n) => {
                    let v = it.next().ok_or_else(|| format!("{x} needs a value"))?;
                    a.values.insert(n.to_string(), v.clone());
                }
                Some(n) if flags.contains(&n) => {
                    a.values.insert(n.to_string(), String::new());
                }
                Some(_) => return Err(format!("unknown option {x}")),
                None => a.rest.push(x.clone()),
            }
        }
        Ok(a)
    }
    fn get(&self, n: &str) -> Option<&str> {
        self.values.get(n).map(|s| s.as_str())
    }
    fn number(&self, n: &str, default: u64) -> Result<u64, String> {
        self.get(n).map_or(Ok(default), |v| v.parse().map_err(|_| format!("--{n}: `{v}` is not a number")))
    }
}

fn ppm(s: &Snes) -> Vec<u8> {
    let h = s.ppu.height();
    let mut out = format!("P6\n{WIDTH} {h}\n255\n").into_bytes();
    for &c in &s.ppu.frame[..WIDTH * h] {
        for sh in [0, 5, 10] {
            let v = (c >> sh & 31) as u8;
            out.push(v << 3 | v >> 2);
        }
    }
    out
}

/// Two channels of 16 bits, 32 000 times a second.
fn wav(sound: &[i16]) -> Vec<u8> {
    let bytes = 2 * sound.len() as u32;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    out.extend(32000u32.to_le_bytes());
    out.extend(128000u32.to_le_bytes());
    out.extend(b"\x04\0\x10\0data");
    out.extend(bytes.to_le_bytes());
    out.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// FNV-1a.
fn fnv(it: impl Iterator<Item = u64>) -> u64 {
    it.fold(0xcbf2_9ce4_8422_2325, |h, c| (h ^ c).wrapping_mul(0x100_0000_01b3))
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |c, &b| (0..8).fold(c ^ b as u32, |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}

fn frame_hash(s: &Snes) -> u64 {
    fnv(s.ppu.frame.iter().map(|&c| c as u64))
}

/// `--pad` and `--pad2`: the buttons held from each frame (or tick) on.
fn pad_script(a: &Args, option: &str) -> Result<BTreeMap<u64, u16>, String> {
    let mut pads = BTreeMap::new();
    for p in a.get(option).unwrap_or("").split(',').filter(|p| !p.is_empty()) {
        let (f, b) = p.split_once('=').ok_or(format!("--{option} takes NUMBER=BUTTONS"))?;
        pads.insert(f.parse::<u64>().map_err(|_| format!("`{f}` is not a number"))?, buttons(b.split('+'))?);
    }
    Ok(pads)
}

/// `--mouse`: how far to the right and down in each frame from each on, and the
/// buttons held.
fn mouse_script(a: &Args) -> Result<BTreeMap<u64, Mouse>, String> {
    let mut moves = BTreeMap::new();
    for p in a.get("mouse").unwrap_or("").split(',').filter(|p| !p.is_empty()) {
        let wrong = || format!("--mouse takes FRAME=RIGHT:DOWN[:L][:R], not `{p}`");
        let (f, rest) = p.split_once('=').ok_or_else(wrong)?;
        let mut parts = rest.split(':');
        let mut number = || parts.next().and_then(|n| n.parse::<i32>().ok()).ok_or_else(wrong);
        let mut m = Mouse { right: number()?, down: number()?, ..Mouse::default() };
        for b in parts {
            m.buttons |= match b {
                "L" => 1,
                "R" => 2,
                _ => return Err(wrong()),
            };
        }
        moves.insert(f.parse().map_err(|_| wrong())?, m);
    }
    Ok(moves)
}

/// `--shots DIR@N`.
fn shots(a: &Args) -> Result<Option<(&str, u64)>, String> {
    let Some(v) = a.get("shots") else { return Ok(None) };
    let (dir, n) = v.split_once('@').ok_or("--shots takes DIR@N")?;
    Ok(Some((dir, n.parse::<u64>().ok().filter(|n| *n > 0).ok_or("--shots takes DIR@N")?)))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let a = Args::parse(
        args,
        &["frames", "until", "watch", "pad", "pad2", "mouse", "ppm", "wav", "fill", "shots", "vram", "profile", "profile-from", "source", "rows"],
        &["hash", "stats", "allow-faults"],
    )?;
    let [rom] = &a.rest[..] else { return Err("run takes one ROM".into()) };
    let mut s = load(Path::new(rom), hex(a.get("fill").unwrap_or("55"))? as u8)?;
    let frames = a.number("frames", 600)?;
    s.apu.sound_chip().record = a.get("wav").is_some();
    let until = match a.get("until") {
        Some(u) => {
            let (l, r) = u.split_once('=').ok_or("--until takes ADDR=VALUE")?;
            Some((hex(l)?, hex(r)? as u16))
        }
        None => None,
    };
    let (pads, second) = (pad_script(&a, "pad")?, pad_script(&a, "pad2")?);
    let moves = mouse_script(&a)?;
    let mut mouse = None;
    let shots = shots(&a)?;
    let mut last = None;
    let mut reached = until.is_none();
    let symbols = a.get("profile").map(|p| std::fs::read(p).map_err(|e| format!("{p}: {e}"))).transpose()?;
    let from = a.number("profile-from", 0)?;
    let mut profile = Profile::default();
    while s.frame < frames && !s.cpu.stopped {
        if let Some(b) = pads.get(&s.frame) {
            s.devices.pads[0] = *b;
        }
        if let Some(b) = second.get(&s.frame) {
            s.devices.pads[1] = *b;
        }
        if a.get("mouse").is_some() {
            mouse = moves.get(&s.frame).or(mouse);
            let (now, m) = (s.devices.mice[0].get_or_insert_with(Mouse::default), mouse.cloned().unwrap_or_default());
            (now.right, now.down, now.buttons) = (now.right + m.right, now.down + m.down, m.buttons);
        }
        // Every picture is needed for hashes, else only those written.
        let shot = shots.is_some_and(|(_, n)| (s.frame + 1) % n == 0);
        s.draw = a.get("hash").is_some() || shot || a.get("ppm").is_some() && (until.is_some() || s.frame + 1 == frames);
        if symbols.is_some() && s.frame >= from {
            let frame = s.frame;
            while s.frame == frame && !s.cpu.stopped {
                profile.step(&mut s);
            }
        } else {
            s.run_frame();
        }
        if let Some((dir, _)) = shots.filter(|(_, n)| s.frame % n == 0) {
            let f = format!("{dir}/{:05}.ppm", s.frame);
            std::fs::write(&f, ppm(&s)).map_err(|e| format!("{f}: {e}"))?;
        }
        if a.get("hash").is_some() {
            let h = frame_hash(&s);
            if last != Some(h) {
                println!("frame {} {h:016x}", s.frame);
                last = Some(h);
            }
        }
        if let Some((at, v)) = until {
            if s.peek16(at) == v {
                reached = true;
                break;
            }
        }
    }
    if let Some(f) = a.get("ppm") {
        std::fs::write(f, ppm(&s)).map_err(|e| format!("{f}: {e}"))?;
    }
    if let Some(f) = a.get("wav") {
        std::fs::write(f, wav(&s.apu.sound_chip().sound)).map_err(|e| format!("{f}: {e}"))?;
    }
    if let Some(f) = a.get("vram") {
        let bytes: Vec<u8> = s.ppu.vram.iter().flat_map(|w| w.to_le_bytes()).collect();
        std::fs::write(f, bytes).map_err(|e| format!("{f}: {e}"))?;
    }
    for w in a.get("watch").unwrap_or("").split(',').filter(|w| !w.is_empty()) {
        println!("{w} {:04x}", s.peek16(hex(w)?));
    }
    if a.get("stats").is_some() {
        let t = s.stats;
        println!(
            "{} frames, {} master clocks, {} instructions, {} NMIs, {} IRQs, {} DMAs ({} bytes)",
            s.frame, s.clock, t.instructions, t.nmis, t.irqs, t.dmas, t.dma_bytes
        );
        if s.ppu.lost_writes > 0 {
            println!("{} bytes written to video memory while the picture was being drawn: a console ignores them", s.ppu.lost_writes);
        }
    }
    if let Some(symbols) = symbols {
        let sources: Vec<&Path> = a.get("source").unwrap_or("").split(',').filter(|d| !d.is_empty()).map(Path::new).collect();
        print!("{}", profile.report(&String::from_utf8_lossy(&symbols), &sources, a.number("rows", 25)? as usize));
    }
    for f in &s.faults {
        eprintln!("fault: ${:02x}:{:04x} {}", f.pc >> 16, f.pc & 0xffff, f.what);
    }
    if !reached {
        eprintln!("--until was not reached in {} frames", s.frame);
    }
    let bad = !reached || !s.faults.is_empty() && a.get("allow-faults").is_none();
    Ok(ExitCode::from(bad as u8))
}

struct Tick {
    frame: u64,
    clocks: u64,
    picture: u64,
    state: Vec<u32>,
}

fn ticks(args: &[String]) -> Result<ExitCode, String> {
    let a = Args::parse(args, &["clock", "ticks", "state", "pad", "dump", "shots", "frames", "fill", "pictures", "costs"], &["allow-faults"])?;
    let [rom] = &a.rest[..] else { return Err("ticks takes one ROM".into()) };
    let mut s = load(Path::new(rom), hex(a.get("fill").unwrap_or("0"))? as u8)?;
    let clock = hex(a.get("clock").ok_or("ticks needs --clock")?)?;
    let count = a.number("ticks", 600)? as usize;
    let every = a.number("pictures", 1)?.max(1);
    let frames = a.number("frames", 8 * count as u64 + 600)?;
    let mut regions = Vec::new();
    for r in a.get("state").unwrap_or("").split(',').filter(|r| !r.is_empty()) {
        let (at, n) = r.split_once(':').ok_or("--state takes ADDR:SIZE")?;
        regions.push((hex(at)?, n.parse::<u32>().map_err(|_| format!("`{n}` is not a size"))?));
    }
    let dump: Vec<&str> = a.get("dump").unwrap_or("").split(',').collect();
    let (pads, shots) = (pad_script(&a, "pad")?, shots(&a)?);
    let mut rows: Vec<Tick> = Vec::new();
    // Ticks whose picture is still to come: first the NMI that ends the
    // game's wait (one can come between the end of a tick and the wait), then
    // the whole frame after it.
    let (mut before_nmi, mut drawing) = (None, None);
    let mut now = s.peek16(clock);
    let mut busy = 0;
    let mut costs: Option<HashMap<u32, (u64, u64)>> = a.get("costs").map(|_| HashMap::new());
    s.devices.pads[0] = pads.get(&0).copied().unwrap_or(0);
    while s.frame < frames && !s.cpu.stopped && (rows.len() < count || before_nmi.is_some() || drawing.is_some()) {
        let (frame, nmis, start, waiting) = (s.frame, s.stats.nmis, s.clock, s.cpu.waiting);
        let (pc, ran) = (s.cpu.pc24() & 0x7f_ffff, s.stats.instructions);
        s.step();
        if !waiting {
            busy += s.clock - start;
            if let Some(c) = costs.as_mut().filter(|_| s.stats.instructions != ran) {
                let e = c.entry(pc).or_default();
                *e = (e.0 + 1, e.1 + s.clock - start);
            }
        }
        if s.frame != frame {
            if let Some(t) = drawing.take() {
                rows[t as usize].picture = frame_hash(&s);
                if let Some((dir, _)) = shots.filter(|(_, n)| (t + 1) % n == 0) {
                    let f = format!("{dir}/{:05}.ppm", t + 1);
                    std::fs::write(&f, ppm(&s)).map_err(|e| format!("{f}: {e}"))?;
                }
            }
        }
        if waiting && s.stats.nmis != nmis {
            drawing = before_nmi.take().filter(|t| (t + 1) % every == 0);
            s.draw = drawing.is_some();
        }
        if s.peek16(clock) != now {
            now = s.peek16(clock);
            if let Some(b) = pads.get(&(now as u64)) {
                s.devices.pads[0] = *b;
            }
            if rows.len() < count {
                let mut state = Vec::new();
                for &(at, n) in &regions {
                    let bytes: Vec<u8> = (0..n).map(|i| s.peek(at + i)).collect();
                    state.push(crc32(&bytes));
                    if dump.contains(&now.to_string().as_str()) {
                        println!("dump {now} {at:06x} {}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
                    }
                }
                before_nmi = Some(rows.len() as u64);
                rows.push(Tick { frame: s.frame, clocks: std::mem::take(&mut busy), picture: 0, state });
            }
        }
    }
    for (i, t) in rows.iter().enumerate() {
        let state: String = t.state.iter().map(|h| format!(" {h:08x}")).collect();
        println!("tick {} {} {} {:016x}{state}", i + 1, t.frame, t.clocks, t.picture);
    }
    for f in &s.faults {
        eprintln!("fault: ${:02x}:{:04x} {}", f.pc >> 16, f.pc & 0xffff, f.what);
    }
    if let (Some(path), Some(costs)) = (a.get("costs"), costs) {
        let mut rows: Vec<_> = costs.into_iter().collect();
        rows.sort_unstable();
        let text: String = rows.iter().map(|(pc, (n, clocks))| format!("{pc:06x} {n} {clocks}\n")).collect();
        std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
    }
    if s.ppu.lost_writes > 0 {
        let (frame, line, pc) = s.first_lost.unwrap_or_default();
        println!("lost {} from frame {frame}, line {line}, at {:02x}:{:04x}", s.ppu.lost_writes, pc >> 16, pc & 0xffff);
    }
    if rows.len() < count {
        eprintln!("only {} of {count} ticks in {} frames", rows.len(), s.frame);
    }
    let bad = rows.len() < count || !s.faults.is_empty() && a.get("allow-faults").is_none();
    Ok(ExitCode::from(bad as u8))
}

struct Watch {
    name: String,
    addr: u32,
    size: u32,
    signed: bool,
}

impl Watch {
    fn parse(s: &str) -> Result<Watch, String> {
        let p: Vec<&str> = s.split(':').collect();
        let [name, addr, size] = p[..] else { return Err(format!("watch `{s}` is not NAME:ADDR:SIZE")) };
        let signed = size.starts_with('s');
        let size = size.trim_start_matches('s').parse().ok().filter(|n| (1..=4).contains(n)).ok_or_else(|| format!("bad size in watch `{s}`"))?;
        Ok(Watch { name: name.into(), addr: hex(addr)?, size, signed })
    }
    fn value(&self, s: &Snes) -> i64 {
        let v = (0..self.size).fold(0i64, |v, i| v | (s.peek(self.addr + i) as i64) << (8 * i));
        let sh = 64 - 8 * self.size;
        if self.signed {
            v << sh >> sh
        } else {
            v
        }
    }
}

/// Labels of a wlalink symbol file, for charging instructions to code.
fn symbols(path: &str) -> Result<Vec<(u32, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let mut v: Vec<(u32, String)> = text
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let a = u32::from_str_radix(&it.next()?.replace(':', ""), 16).ok()?;
            let n = it.next()?;
            let skip = n.starts_with("__") || n.starts_with("_far") || n.starts_with("_skip") || n.starts_with("SECTION") || n.contains('@');
            (!skip && a & 0xffff >= 0x8000 && !matches!(a >> 16, 0x7e | 0x7f)).then(|| (a & 0x7f_ffff, n.to_string()))
        })
        .collect();
    // Of several names at one address the last in the file is used.
    v.reverse();
    v.sort_by_key(|(a, _)| *a);
    v.dedup_by_key(|(a, _)| *a);
    Ok(v)
}

fn trace(args: &[String]) -> Result<ExitCode, String> {
    let a = Args::parse(args, &["rom", "script", "out", "watches", "profile", "profile-from", "profile-to"], &[])?;
    let need = |n: &str| a.get(n).ok_or_else(|| format!("trace needs --{n}"));
    let mut s = load(Path::new(need("rom")?), 0)?;
    let out = PathBuf::from(need("out")?);
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let watches: Vec<Watch> = need("watches")?.split(',').map(Watch::parse).collect::<Result<_, _>>()?;
    let script = need("script")?;
    let text = std::fs::read_to_string(script).map_err(|e| format!("{script}: {e}"))?;
    let steps: Vec<serde_json::Value> = serde_json::from_str(&text).map_err(|e| format!("{script}: {e}"))?;
    let profile = a.get("profile").map(symbols).transpose()?;
    let (from, to) = (a.number("profile-from", 0)?, a.number("profile-to", u64::MAX)?);
    let mut counts: HashMap<u32, u64> = HashMap::new();
    let mut profiled = 0u64;
    let mut csv = format!("frame,pad{}\n", watches.iter().map(|w| format!(",{}", w.name)).collect::<String>());
    let mut row = 0u64;
    for step in &steps {
        let pad = match step.get("buttons").or(step.get("pad")) {
            Some(serde_json::Value::Array(l)) => buttons(l.iter().filter_map(|b| b.as_str()))?,
            Some(serde_json::Value::String(b)) => buttons(b.split(['+', ',']))?,
            Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0) as u16,
            _ => 0,
        };
        let until = match step.get("until").and_then(|u| u.as_str()) {
            Some(u) => {
                let (n, v) = u.split_once('=').ok_or_else(|| format!("bad condition `{u}`"))?;
                let w = watches.iter().find(|w| w.name == n).ok_or_else(|| format!("`{u}`: no such watch"))?;
                Some((w, v.parse::<i64>().map_err(|_| format!("bad condition `{u}`"))?))
            }
            None => None,
        };
        let n = step.get(if until.is_some() { "max" } else { "frames" }).and_then(|v| v.as_u64()).unwrap_or(1);
        for _ in 0..n {
            s.devices.pads[0] = pad;
            if profile.is_some() && (from..to).contains(&row) {
                let f = s.frame;
                while s.frame == f && !s.cpu.stopped {
                    let before = s.stats.instructions;
                    let pc = s.cpu.pc24() & 0x7f_ffff;
                    s.step();
                    if s.stats.instructions != before {
                        *counts.entry(pc).or_default() += 1;
                    }
                }
                profiled += 1;
            } else {
                s.run_frame();
            }
            let _ = write!(csv, "{row},{pad:04x}");
            for w in &watches {
                let _ = write!(csv, ",{}", w.value(&s));
            }
            csv.push('\n');
            row += 1;
            if until.is_some_and(|(w, v)| w.value(&s) == v) {
                break;
            }
        }
    }
    let write = |name: &str, text: &str| std::fs::write(out.join(name), text).map_err(|e| format!("{}: {e}", out.join(name).display()));
    write("trace.csv", &csv)?;
    if let Some(syms) = profile {
        let mut by: HashMap<&str, u64> = HashMap::new();
        for (pc, n) in &counts {
            let i = syms.partition_point(|(a, _)| a <= pc);
            *by.entry(if i == 0 { "(unlabelled)" } else { &syms[i - 1].1 }).or_default() += n;
        }
        let total: u64 = counts.values().sum();
        let frames = profiled.max(1) as f64;
        let mut rows: Vec<_> = by.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let mut t = format!("{profiled} frames, {} instructions a frame\n\n", total / profiled.max(1));
        for (n, c) in rows {
            let _ = writeln!(t, "{:.3} {:.2}% {n}", c as f64 / frames, 100.0 * c as f64 / total.max(1) as f64);
        }
        write("profile.txt", &t)?;
    }
    for f in &s.faults {
        eprintln!("fault: ${:02x}:{:04x} {}", f.pc >> 16, f.pc & 0xffff, f.what);
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(|s| s.as_str()) {
        Some("run") => run(&args[1..]),
        Some("ticks") => ticks(&args[1..]),
        Some("trace") => trace(&args[1..]),
        Some("--help" | "-h" | "help") => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("--version") => {
            println!("loomcc-emu {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    r.unwrap_or_else(|e| {
        eprintln!("loomcc-emu: {e}");
        ExitCode::from(2)
    })
}
