//! `loomcc-emu run --profile`: where a program's time goes, by function and,
//! when loomcc was run with `-g`, by line of C.

use crate::Snes;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

/// Master clocks of a frame (NTSC, 262 lines).
const FRAME: f64 = 357_368.0;

#[derive(Default)]
pub struct Profile {
    /// By address: times run and master clocks.
    costs: HashMap<u32, (u64, u64)>,
    waiting: u64,
    frames: u64,
}

/// What a label of the symbol file says.
#[derive(Debug, PartialEq)]
enum Label<'a> {
    Function(&'a str),
    /// `-g`'s: file and line.
    Line(String, u32),
    /// Of a place inside a function.
    Inner,
}

fn read_label(name: &str) -> Label<'_> {
    if name.starts_with('_') || name.starts_with("SECTION") || name.contains('@') {
        return Label::Inner;
    }
    // loomcc's own names: `lcb_f` for f's code, `lcsgame_2_f` for a static
    // function of the program's second file, `lcsgame_at_main_c_120_7`.
    let plain = name.strip_prefix("lcb_").unwrap_or(name);
    let Some(private) = plain.strip_prefix("lcs") else { return Label::Function(plain) };
    if let Some((_, place)) = private.split_once("_at_") {
        let mut parts = place.rsplitn(3, '_');
        if let (Some(_), Some(Ok(line)), Some(file)) = (parts.next(), parts.next().map(str::parse), parts.next()) {
            let file = match file.rsplit_once('_') {
                Some((stem, end @ ("c" | "h"))) => format!("{stem}.{end}"),
                _ => file.to_string(),
            };
            return Label::Line(file, line);
        }
    }
    // The first number between underscores ends the prefix.
    let mut at = 0;
    for part in private.split('_') {
        at += part.len() + 1;
        if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) && at < private.len() {
            return Label::Function(&private[at..]);
        }
    }
    Label::Function(plain)
}

struct Symbols<'a> {
    functions: Vec<(u32, &'a str)>,
    lines: Vec<(u32, (String, u32))>,
}

impl<'a> Symbols<'a> {
    /// A wlalink symbol file: `bank:address name` lines.
    fn read(text: &'a str) -> Symbols<'a> {
        let mut s = Symbols { functions: vec![], lines: vec![] };
        let mut labels = true;
        for l in text.lines() {
            if l.starts_with('[') {
                labels = l.starts_with("[labels]");
            }
            if !labels {
                continue;
            }
            let mut words = l.split_whitespace();
            let (Some(at), Some(name)) = (words.next(), words.next()) else { continue };
            let Ok(at) = u32::from_str_radix(&at.replace(':', ""), 16) else { continue };
            if at & 0xffff < 0x8000 || matches!(at >> 16, 0x7e | 0x7f) {
                continue;
            }
            match read_label(name) {
                Label::Function(f) => s.functions.push((at & 0x7f_ffff, f)),
                Label::Line(f, n) => s.lines.push((at & 0x7f_ffff, (f, n))),
                Label::Inner => {}
            }
        }
        s.functions.sort();
        s.lines.sort();
        s
    }

    fn function(&self, pc: u32) -> (u32, &'a str) {
        match self.functions.partition_point(|(a, _)| *a <= pc) {
            0 => (0, "(no label)"),
            i => self.functions[i - 1],
        }
    }

    /// The line of the function's code at `pc`.
    fn line(&self, pc: u32, function: u32) -> Option<&(String, u32)> {
        let i = self.lines.partition_point(|(a, _)| *a <= pc);
        self.lines[..i].last().filter(|(a, _)| *a >= function && a >> 16 == pc >> 16).map(|(_, l)| l)
    }
}

/// The text of a line of a file in one of `dirs`.
fn source_line(dirs: &[&Path], file: &str, line: u32, read: &mut HashMap<String, Vec<String>>) -> String {
    let lines = read.entry(file.to_string()).or_insert_with(|| {
        // The label has lost what is not a letter or digit in the name.
        let same = |n: &str| n.len() == file.len() && n.chars().zip(file.chars()).all(|(a, b)| a == b || b == '_' && !a.is_ascii_alphanumeric());
        let mut found = dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|e| e.path());
        let path = found.find(|p| p.file_name().is_some_and(|n| same(&n.to_string_lossy())));
        let bytes = path.and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
        String::from_utf8_lossy(&bytes).lines().map(|l| l.trim().to_string()).collect()
    });
    lines.get(line as usize - 1).cloned().unwrap_or_default()
}

impl Profile {
    /// Runs one instruction and counts it.
    pub fn step(&mut self, s: &mut Snes) {
        let (frame, start, ran, waiting) = (s.frame, s.clock, s.stats.instructions, s.cpu.waiting);
        let pc = s.cpu.pc24() & 0x7f_ffff;
        s.step();
        let clocks = s.clock - start;
        if waiting {
            self.waiting += clocks;
        } else {
            let e = self.costs.entry(pc).or_default();
            *e = (e.0 + (s.stats.instructions != ran) as u64, e.1 + clocks);
        }
        self.frames += (s.frame != frame) as u64;
    }

    /// `symbols`: the text of the program's .sym file; `sources`: folders
    /// with its C files, to show the lines; `rows`: how many of each table.
    pub fn report(&self, symbols: &str, sources: &[&Path], rows: usize) -> String {
        let symbols = Symbols::read(symbols);
        let mut functions: HashMap<&str, u64> = HashMap::new();
        let mut lines: HashMap<(&(String, u32), &str), (u64, u64)> = HashMap::new();
        for (&pc, &(n, clocks)) in &self.costs {
            let (at, name) = symbols.function(pc);
            *functions.entry(name).or_default() += clocks;
            if let Some(l) = symbols.line(pc, at) {
                let e = lines.entry((l, name)).or_default();
                // How often a line ran: its most frequent instruction.
                *e = (e.0.max(n), e.1 + clocks);
            }
        }
        let busy: u64 = self.costs.values().map(|c| c.1).sum();
        let frames = self.frames.max(1) as f64;
        let mut out = format!("{} frames; busy for {:.0}% of the time", self.frames, 100.0 * busy as f64 / (busy + self.waiting).max(1) as f64);
        if self.waiting == 0 {
            out.push_str(" (the program does not wait with WAI)");
        }
        out.push_str("\n\n  % of a frame  % of all  function\n");
        let share = |c: u64| format!("{:13.2}% {:8.1}%", 100.0 * c as f64 / frames / FRAME, 100.0 * c as f64 / busy.max(1) as f64);
        let mut table: Vec<_> = functions.into_iter().collect();
        table.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        for (name, c) in table.iter().take(rows) {
            let _ = writeln!(out, "{}  {name}", share(*c));
        }
        if symbols.lines.is_empty() {
            out.push_str("\n(For the time of each line, compile with loomcc -g.)\n");
            return out;
        }
        out.push_str("\n  % of a frame  % of all  times a frame  line\n");
        let mut table: Vec<_> = lines.into_iter().collect();
        table.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then(a.0.cmp(&b.0)));
        let mut read = HashMap::new();
        for (((file, line), name), (n, c)) in table.iter().take(rows) {
            let text = source_line(sources, file, *line, &mut read);
            let place = format!("{file}:{line} ({name})");
            let _ = writeln!(out, "{} {:14.2}  {}", share(*c), *n as f64 / frames, format!("{place:32} {text}").trim_end());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(read_label("lcb_sprite"), Label::Function("sprite"));
        assert_eq!(read_label("lcb_lcsmy_game_3_put_2_x"), Label::Function("put_2_x"));
        assert_eq!(read_label("lcsgame_at_my_file_c_120_7"), Label::Line("my_file.c".into(), 120));
        assert_eq!(read_label("consoleInit"), Label::Function("consoleInit"));
        assert_eq!(read_label("__gamef3b2"), Label::Inner);
        assert_eq!(read_label("lcssprite"), Label::Function("lcssprite"));
    }

    #[test]
    fn lines_end_with_their_function() {
        let s = Symbols::read("[labels]\n00:8000 lcb_f\n00:8000 lcsg_at_a_c_3_1\n00:8010 lcsg_at_a_c_5_2\n00:8020 waitForVBlank\n7e:9000 x\n80:8030 g\n");
        assert_eq!(s.function(0x8011), (0x8000, "f"));
        assert_eq!(s.line(0x800f, 0x8000), Some(&("a.c".to_string(), 3)));
        assert_eq!(s.line(0x8010, 0x8000), Some(&("a.c".to_string(), 5)));
        assert_eq!(s.line(0x8025, 0x8020), None);
        assert_eq!(s.function(0x8031).1, "g");
    }
}
