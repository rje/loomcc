//! `--standalone`: ROMs with loomcc's own library, run in crates/emu.

use loomcc_emu::{Mouse, Snes};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Compiles a file of the repository without PVSnesLib; the ROM and its symbols.
fn build(name: &str, file: &str, options: &[&str]) -> (Snes, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let rom: PathBuf = std::env::temp_dir().join(format!("loomcc-own-{name}-{}.sfc", std::process::id()));
    let mut c = Command::new(env!("CARGO_BIN_EXE_loomcc"));
    let o = c.env_remove("PVSNESLIB_HOME").args(["--standalone", "-Werror"]).args(options).arg(root.join(file)).arg("-o").arg(&rom).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let symbols = std::fs::read_to_string(rom.with_extension("sym")).unwrap();
    let snes = Snes::new(std::fs::read(&rom).unwrap(), 0x55).unwrap();
    std::fs::remove_file(rom.with_extension("sym")).unwrap();
    std::fs::remove_file(rom).unwrap();
    (snes, symbols)
}

fn address(symbols: &str, name: &str) -> u32 {
    let line = symbols.lines().find(|l| l.split(' ').nth(1) == Some(name)).unwrap_or_else(|| panic!("no {name}"));
    u32::from_str_radix(&line.split(' ').next().unwrap().replace(':', ""), 16).unwrap()
}

#[test]
fn the_library_works() {
    for (n, options) in [&["-O2"][..], &["-O0"], &["-Os"], &["-H"], &["--slowrom"], &["-H", "--slowrom"]].into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("runtime{n}"), "tests/standalone/runtime.c", options);
        let (done, wrong) = (address(&symbols, "done"), address(&symbols, "wrong"));
        for frame in 0..3000 {
            s.devices.pads[0] = if (800..830).contains(&frame) { 0x1000 } else { 0 };
            s.run_frame();
            if s.peek16(done) == 0x600d || !s.faults.is_empty() {
                break;
            }
        }
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
        assert_eq!(s.peek16(done), 0x600d, "{options:?}: it does not end");
        assert_eq!((s.peek16(wrong), s.peek16(wrong + 2)), (0, 0), "{options:?}: the checks that failed, a bit for each");
    }
}

#[test]
fn text_is_on_the_screen() {
    let (mut s, _) = build("hello", "examples/hello/hello.c", &[]);
    (0..60).for_each(|_| s.run_frame());
    // The map is at $0400; characters are numbered from the space.
    let row = |y: usize| (0..32).map(|x| (s.ppu.vram[0x400 + 32 * y + x] as u8 + b' ') as char).collect::<String>();
    assert_eq!(row(0).trim_end(), "Hello from C on the SNES!");
    assert!(row(8).starts_with("frame    5"), "{}", row(8));
    assert!(s.faults.is_empty());
}

#[test]
fn pictures_are_on_the_screen() {
    let (mut s, _) = build("picture", "examples/picture/picture.c", &[]);
    s.draw = true;
    let rgb = |r: u16, g: u16, b: u16| r >> 3 | (g >> 3) << 5 | (b >> 3) << 10;
    let mut at = |frames: usize, pad: u16, x: usize, y: usize| {
        s.devices.pads[0] = pad;
        (0..frames).for_each(|_| s.run_frame());
        assert!(s.faults.is_empty(), "{}", s.faults[0].what);
        s.ppu.frame[y * loomcc_emu::ppu::WIDTH + x] & 0x7fff
    };
    // As examples/picture/night.png and bird.png have them: the moon, the ground, the bird.
    assert_eq!(at(20, 0, 210, 40), rgb(248, 240, 200));
    assert_eq!(at(0, 0, 10, 220), rgb(16, 40, 40));
    assert_eq!(at(0, 0, 48, 105), rgb(248, 200, 64));
    // It flies to the right.
    assert_eq!(at(30, 0x0100, 78, 105), rgb(248, 200, 64));
}

const BUILDS: [&[&str]; 6] = [&["-O2"], &["-O0"], &["-Os"], &["-H"], &["--slowrom"], &["-O0", "-H", "--slowrom"]];

#[test]
fn functions_run_at_lines_of_the_screen() {
    for (n, options) in BUILDS.into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("lines{n}"), "tests/standalone/lines.c", options);
        s.draw = true;
        let of = |name| address(&symbols, name);
        (0..60).for_each(|_| s.run_frame());
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
        let row = |y: usize| s.ppu.frame[y * loomcc_emu::ppu::WIDTH] & 0x7fff;
        let rows: Vec<u16> = [0, 39, 40, 99, 100, 179, 180, 223].map(row).to_vec();
        assert_eq!(rows, [0, 0, 31, 31, 31 << 5, 31 << 5, 31 << 10, 31 << 10], "{options:?}");
        assert_eq!(s.peek16(of("wrong")), 0, "{options:?}: the program under it goes wrong");
        assert!(s.peek16(of("rounds")) > 20 && s.peek16(of("calls")) > 50, "{options:?}");
    }
}

#[test]
fn they_run_while_the_beam_is_out_of_the_picture() {
    for (n, options) in BUILDS.into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("beam{n}"), "tests/standalone/beam.c", options);
        let calls = address(&symbols, "calls");
        for _ in 0..900 {
            s.run_frame();
            if s.peek16(calls) & 0x8000 != 0 {
                break;
            }
        }
        assert!(s.peek16(calls) > 0x8000 + 20, "{options:?}");
        let [first, last, done] = ["first", "last", "done"].map(|n| s.peek16(address(&symbols, n)));
        // The picture ends at dot 274, and the next line of it starts at 340 + 22.
        assert!(first >= 274 && last < 310 && done < 362, "{options:?}: {first} to {last}, written at {done}");
    }
}

#[test]
fn music_and_sounds_are_heard() {
    let file = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sound/jump.wav")).unwrap();
    let jump = loomcc_sound::convert(&file, loomcc_sound::Part::Sounds).unwrap();
    for (n, options) in BUILDS.into_iter().enumerate() {
        let (mut s, _) = build(&format!("sound{n}"), "examples/sound/sound.c", options);
        s.apu.sound_chip().record = true;
        for frame in 0..500 {
            s.devices.pads[0] = if (300..310).contains(&frame) { 0x80 } else { 0 };
            s.run_frame();
        }
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
        let chip = s.apu.sound_chip().clone();
        // The bass is on rows 0, 3, 6, 8, 11 and 14 of each 16, and a row takes
        // 0.12 seconds; a note can be a frame late.
        let bass: Vec<u64> = chip.started.iter().filter(|s| s.1 & 1 != 0).map(|s| s.0).collect();
        assert!(bass.len() > 18, "{options:?}: {bass:?}");
        for (k, at) in bass.iter().enumerate() {
            let row = (k / 6 * 16 + [0, 3, 6, 8, 11, 14][k % 6]) as u64;
            let off = (at - bass[0]).abs_diff(row * 3840);
            assert!(off < 700, "{options:?}: note {k} is {off} samples off");
        }
        // The other sound: once, on the last voice, a frame or two after the button.
        let other: Vec<u64> = chip.started.iter().filter(|s| s.1 & 0x80 != 0).map(|s| s.0).collect();
        assert!(matches!(other[..], [t] if t.abs_diff(301 * 32000 / 60) < 1200), "{options:?}: {other:?}");
        assert_eq!(chip.regs[0x70..0x78], [60, 60, 0, 8, 31, 0, 0, 0x7f], "{options:?}");
        let place = 0x300 + 4 * 31;
        let start = u16::from_le_bytes([s.apu.ram()[place], s.apu.ram()[place + 1]]) as usize;
        assert!(s.apu.ram()[start..].starts_with(&jump[6..]), "{options:?}: the sound has changed on its way");
        // All of it is loud enough to hear and never too loud.
        let from = 2 * (bass[0] as usize + 2000);
        for part in chip.sound[from..].chunks(16000) {
            let most = part.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!((2000..32000).contains(&most), "{options:?}: {most}");
        }
    }
}

/// Runs to the right and jumps over what it sees in the level.
#[test]
fn a_game_can_be_won() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/game/game.c")).unwrap();
    let from = text.find("level[ROWS][COLUMNS + 1] = {").unwrap();
    let level: Vec<&[u8]> = text[from..].lines().skip(1).take(13).map(|l| &l.as_bytes()[3..99]).collect();
    let solid = |x: usize, y: usize| b"ge=".contains(&level[y.min(12)][x.min(95)]);
    let mut seen = vec![];
    for (n, options) in [BUILDS[0], BUILDS[2], BUILDS[5]].into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("game{n}"), "examples/game/game.c", options);
        let line = |l: &&str| l.split(' ').nth(1).is_some_and(|n| n == "fox" || n.ends_with("_fox"));
        let fox = symbols.lines().find(line).unwrap().split(' ').next().unwrap().replace(':', "");
        let fox = u32::from_str_radix(&fox, 16).unwrap();
        let bar = |s: &Snes, y: usize| (0..32).map(|x| (s.ppu.vram[0xc00 + 32 * y + x] as u8 + b' ') as char).collect::<String>();
        let mut frame = 0;
        // (Loading takes its time.)
        while !bar(&s, 1).contains("Press Start") {
            s.run_frame();
            frame += 1;
            assert!(frame < 300, "{options:?}");
        }
        s.devices.pads[0] = 0x1000;
        while !bar(&s, 1).contains("TIME") {
            s.run_frame();
        }
        let begin = s.frame;
        while !bar(&s, 0).contains("HOME") {
            let (x, y) = (s.peek16(fox) as usize >> 4, (s.peek16(fox + 2) as usize >> 4) - 16);
            let (ahead, feet) = ((x + 22) / 16, (y + 8) / 16);
            let trouble = solid(ahead, feet) || level[(feet + 1).min(12)][ahead.min(95)] == b'^';
            let press = trouble && s.devices.pads[0] & 0x8000 == 0;
            s.devices.pads[0] = 0x100 | if press || (s.peek16(fox + 6) as i16) < 0 { 0x8000 } else { 0 };
            s.run_frame();
            assert!(s.frame < begin + 3000, "{options:?}: still at {x}, {y}: {}", bar(&s, 1));
        }
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
        assert_eq!(s.ppu.lost_writes, 0, "{options:?}: writes to video memory outside of vertical blanking");
        (0..3).for_each(|_| s.run_frame());
        seen.push((bar(&s, 0), s.frame - begin));
    }
    let (first, frames) = &seen[0];
    let seconds: u64 = first.split(' ').rev().find_map(|w| w.parse().ok()).unwrap();
    assert!(seconds.abs_diff(frames / 60) <= 1, "{first}, in {frames} frames");
    assert!(seen.iter().all(|s| s.0 == *first), "{seen:?}");
}

#[test]
fn a_mouse_and_five_joypads_are_read() {
    for (n, options) in [&["-O2"][..], &["-O0"], &["-Os", "--slowrom"]].into_iter().enumerate() {
        let (mut s, symbols) = build(&format!("input{n}"), "tests/standalone/input.c", options);
        let at = |name| address(&symbols, name);
        let run = |s: &mut Snes, frames: u32| (0..frames).for_each(|_| s.run_frame());
        let place = |s: &Snes| (s.peek16(at("x")) as i16, s.peek16(at("y")) as i16, s.peek(at("held")));
        // Nothing but a joypad.
        s.devices.pads[0] = 0x8000;
        run(&mut s, 30);
        assert_eq!(place(&s), (100, -50, 0), "{options:?}");
        assert_eq!(s.peek16(at("snes_pad")), 0x8000);
        for port in 0..2 {
            s.wram[(at("which") & 0xffff) as usize] = port;
            s.devices.mice = [None, None];
            s.devices.mice[port as usize] = Some(Mouse::default());
            run(&mut s, 3);
            let (x, y, held) = place(&s);
            assert_eq!(held, 0x80, "{options:?}, port {port}");
            for (right, down, buttons) in [(5, 0, 0), (-3, 127, 1), (0, -127, 2), (-100, -1, 3), (40, 7, 0)] {
                *s.devices.mice[port as usize].as_mut().unwrap() = Mouse { right, down, buttons, speed: 0 };
                run(&mut s, 1);
                s.devices.mice[port as usize].as_mut().unwrap().buttons = 0;
            }
            run(&mut s, 3);
            assert_eq!(place(&s), (x - 58, y + 6, 0x80), "{options:?}, port {port}");
            s.devices.mice[port as usize].as_mut().unwrap().buttons = 2;
            run(&mut s, 3);
            assert_eq!(s.peek(at("held")), 0x82);
            // (It is no joypad.)
            assert_eq!(s.peek16(at("snes_pad") + 2 * port as u32), 0);
        }
        // Another speed.
        s.wram[(at("which") & 0xffff) as usize] = 0;
        s.wram[(at("wanted_speed") & 0xffff) as usize] = 3;
        s.devices.mice = [Some(Mouse::default()), None];
        run(&mut s, 8);
        assert_eq!(s.devices.mice[0].as_ref().unwrap().speed, 2, "{options:?}");
        // Five joypads, and two without the adapter.
        s.devices.mice = [None, None];
        s.wram[(at("which") & 0xffff) as usize] = 2;
        s.devices.pads = [0x8010, 0x4000, 0, 0x2000];
        s.devices.five = Some([0x1230, 0x0100]);
        run(&mut s, 4);
        let pads = |s: &Snes| (0..5).map(|k| s.peek16(at("pads") + 2 * k)).collect::<Vec<_>>();
        assert_eq!((s.peek(at("there")), pads(&s)), (1, vec![0x8010, 0x4000, 0x2000, 0x1230, 0x0100]), "{options:?}");
        assert_eq!(s.peek16(at("snes_pad") + 2), 0x4000);
        s.devices.five = None;
        s.devices.pads[3] = 0;
        run(&mut s, 4);
        assert_eq!((s.peek(at("there")), pads(&s)), (0, vec![0x8010, 0x4000, 0, 0, 0]), "{options:?}");
        let rounds = s.peek16(at("rounds"));
        run(&mut s, 60);
        assert_eq!(s.peek16(at("rounds")) - rounds, 60, "{options:?}: it takes more than a frame");
        assert!(s.faults.is_empty(), "{options:?}: {}", s.faults[0].what);
    }
}

#[test]
fn packed_structures_are_packed() {
    build("packed", "tests/standalone/packed.c", &[]);
}
