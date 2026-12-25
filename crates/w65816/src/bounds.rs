//! What the finished code knows of the carry and of how large values can be.
//!
//! `asl a / clc / adc.b n`: of a small number `asl` leaves the carry clear, so
//! the `clc` can go; so can it after `bcs` was not taken, and where the carry
//! is set `clc / adc #5` is `adc #4`. `and #$ff` of what is below 256 does
//! nothing. For that the carry and the most that A, X, Y and each word of
//! direct page can hold are followed along all ways through a function.

use crate::asm::{Expr, Line, Mode};
use crate::tidy::next;
use std::collections::HashMap;

/// The register whose value N and Z tell of, or which was compared.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Reg {
    A,
    X,
    Y,
}

const WORDS: usize = 24;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Known {
    /// Can the carry be clear, can it be set?
    carry: [bool; 2],
    a: u16,
    x: u16,
    y: u16,
    /// The words at $00, $02, ...
    dp: [u16; WORDS],
    /// N and Z are those of this register, 16 bits.
    flags: Option<Reg>,
    /// They, and the carry, come from comparing it with a number.
    compared: Option<(Reg, u16)>,
    /// A direct-page word that A, X and Y are equal to.
    same: [Option<u8>; 3],
}

const NOTHING: Known = Known { carry: [true; 2], a: 0xffff, x: 0xffff, y: 0xffff, dp: [0xffff; WORDS], flags: None, compared: None, same: [None; 3] };

/// All ones up to the highest one.
fn fill(v: u16) -> u16 {
    if v == 0 {
        0
    } else {
        0xffff >> v.leading_zeros()
    }
}

impl Known {
    fn reg(&mut self, r: Reg) -> &mut u16 {
        match r {
            Reg::A => &mut self.a,
            Reg::X => &mut self.x,
            Reg::Y => &mut self.y,
        }
    }

    fn set(&mut self, r: Reg, most: u16) {
        *self.reg(r) = most;
        self.same[r as usize] = None;
        (self.flags, self.compared) = (Some(r), None);
    }

    fn carry(&mut self, c: Option<bool>) {
        self.carry = match c {
            Some(c) => [!c, c],
            None => [true; 2],
        };
        self.compared = None;
    }

    /// What either holds. `widen`: values that go on growing go far at once.
    fn meet(&mut self, o: &Known, widen: bool) -> bool {
        let old = self.clone();
        self.carry = [self.carry[0] || o.carry[0], self.carry[1] || o.carry[1]];
        let up = |to: &mut u16, from: u16| {
            if from > *to {
                *to = match from {
                    v if !widen => v,
                    0..=0xff => 0xff,
                    0x100..=0x7fff => 0x7fff,
                    _ => 0xffff,
                }
            }
        };
        up(&mut self.a, o.a);
        up(&mut self.x, o.x);
        up(&mut self.y, o.y);
        self.dp.iter_mut().zip(o.dp).for_each(|(to, from)| up(to, from));
        if self.flags != o.flags {
            self.flags = None;
        }
        if self.compared != o.compared {
            self.compared = None;
        }
        self.same.iter_mut().zip(o.same).filter(|(s, o)| **s != *o).for_each(|(s, _)| *s = None);
        *self != old
    }

    fn word(&self, d: u8) -> u16 {
        if d % 2 == 0 {
            self.dp.get(d as usize / 2).copied().unwrap_or(0xffff)
        } else {
            0xffff
        }
    }

    /// `n` bytes go to direct page.
    fn store(&mut self, d: u8, most: u16, n: u32) {
        let (at, whole) = (d as usize / 2, d % 2 == 0);
        self.same.iter_mut().filter(|s| s.is_some_and(|s| s.abs_diff(d) < 2)).for_each(|s| *s = None);
        let mut put = |at: usize, v: u16| {
            if at < WORDS {
                self.dp[at] = v;
            }
        };
        match (n, whole) {
            (2, true) => put(at, most),
            (_, true) => {
                let old = self.word(d);
                if at < WORDS {
                    self.dp[at] = old | 0xff;
                }
            }
            (2, false) => {
                put(at, 0xffff);
                put(at + 1, 0xffff);
            }
            _ => put(at, 0xffff),
        }
    }

    /// The most that an operand of 16 bits can be.
    fn operand(&self, m: &Mode) -> u16 {
        match m {
            Mode::Imm(Expr::Num(n)) => *n as u16,
            Mode::Dp(d) => self.word(*d),
            _ => 0xffff,
        }
    }

    fn step(&mut self, mnem: &str, mode: &Mode, narrow: bool) {
        let index = matches!(mnem, "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy");
        // Stores that can go to any word of direct page.
        let vague = match mode {
            Mode::DpX(_) | Mode::AbsX(Expr::Num(_)) | Mode::AbsY(Expr::Num(_)) => true,
            Mode::Abs(Expr::Num(n)) => n & 0xffff < 0x100,
            _ => false,
        };
        let m = self.operand(mode);
        // In 8 bits the upper half of A stays, and flags are those of half.
        let half = |k: &mut Known, carry: bool| {
            k.a |= 0xff;
            k.same[0] = None;
            (k.flags, k.compared) = (None, None);
            if carry {
                k.carry(None);
            }
        };
        let place = if let Mode::Dp(d) = mode { Some(*d).filter(|d| d % 2 == 0) } else { None };
        match mnem {
            "lda" | "and" | "ora" | "eor" | "txa" | "tya" | "pla" if narrow => half(self, false),
            "inc" | "dec" if narrow && *mode == Mode::Acc => half(self, false),
            "adc" | "sbc" => {
                let most = self.a as u32 + m as u32 + self.carry[1] as u32;
                if narrow {
                    half(self, true);
                } else if mnem == "adc" && most <= 0xffff {
                    self.set(Reg::A, most as u16);
                    self.carry(Some(false));
                } else {
                    self.set(Reg::A, 0xffff);
                    self.carry(None);
                }
            }
            "asl" | "lsr" | "rol" | "ror" if narrow && *mode == Mode::Acc => half(self, true),
            "lda" | "ldx" | "ldy" => {
                let r = match mnem {
                    "lda" => Reg::A,
                    "ldx" => Reg::X,
                    _ => Reg::Y,
                };
                self.set(r, m);
                self.same[r as usize] = place;
            }
            "and" => self.set(Reg::A, self.a.min(m)),
            "ora" | "eor" => self.set(Reg::A, fill(self.a | m)),
            "txa" => self.set(Reg::A, self.x),
            "tya" => self.set(Reg::A, self.y),
            // (All of A, in 8 bits as well.)
            "tax" => self.set(Reg::X, self.a),
            "tay" => self.set(Reg::Y, self.a),
            "txy" => self.set(Reg::Y, self.x),
            "tyx" => self.set(Reg::X, self.y),
            "pla" => self.set(Reg::A, 0xffff),
            "plx" => self.set(Reg::X, 0xffff),
            "ply" => self.set(Reg::Y, 0xffff),
            "inx" => self.set(Reg::X, self.x.saturating_add(1)),
            "iny" => self.set(Reg::Y, self.y.saturating_add(1)),
            "dex" => self.set(Reg::X, 0xffff),
            "dey" => self.set(Reg::Y, 0xffff),
            "xba" => {
                self.a = if self.a < 0x100 { 0xff00 } else { 0xffff };
                self.same[0] = None;
                (self.flags, self.compared) = (None, None);
            }
            "inc" if *mode == Mode::Acc => self.set(Reg::A, self.a.saturating_add(1)),
            "dec" if *mode == Mode::Acc => self.set(Reg::A, 0xffff),
            "asl" | "rol" if *mode == Mode::Acc => {
                let into = mnem == "rol" && self.carry[1];
                if self.a < 0x8000 {
                    self.set(Reg::A, self.a * 2 + into as u16);
                    self.carry(Some(false));
                } else {
                    self.set(Reg::A, 0xffff);
                    self.carry(None);
                }
            }
            "lsr" | "ror" if *mode == Mode::Acc => {
                let into = mnem == "ror" && self.carry[1];
                self.set(Reg::A, if into { 0xffff } else { self.a / 2 });
                self.carry(None);
            }
            "sta" | "stx" | "sty" | "stz" => {
                let most = match mnem {
                    "sta" => self.a,
                    "stx" => self.x,
                    "sty" => self.y,
                    _ => 0,
                };
                match mode {
                    Mode::Dp(d) => {
                        let whole = index || !narrow;
                        self.store(*d, most, if whole { 2 } else { 1 });
                        let r = ["sta", "stx", "sty"].iter().position(|m| *m == mnem);
                        if let Some(r) = r.filter(|_| whole) {
                            self.same[r] = place;
                        }
                    }
                    _ if vague => (self.dp, self.same) = ([0xffff; WORDS], [None; 3]),
                    _ => {}
                }
            }
            "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" | "tsb" | "trb" => {
                match mode {
                    Mode::Dp(d) if !narrow => {
                        let old = self.word(*d);
                        let new = match mnem {
                            "inc" => old.saturating_add(1),
                            "asl" if old < 0x8000 => old * 2,
                            "lsr" => old / 2,
                            _ => 0xffff,
                        };
                        self.store(*d, new, 2);
                    }
                    Mode::Dp(d) => self.store(*d, 0xffff, 1),
                    _ if vague => (self.dp, self.same) = ([0xffff; WORDS], [None; 3]),
                    _ => {}
                }
                (self.flags, self.compared) = (None, None);
                if !matches!(mnem, "inc" | "dec" | "tsb" | "trb") {
                    self.carry(None);
                }
            }
            "cmp" | "cpx" | "cpy" => {
                let r = match mnem {
                    "cmp" => Reg::A,
                    "cpx" => Reg::X,
                    _ => Reg::Y,
                };
                self.flags = None;
                self.carry(None);
                if let (Mode::Imm(Expr::Num(n)), true) = (mode, index || !narrow) {
                    self.compared = Some((r, *n as u16));
                }
            }
            "bit" => (self.flags, self.compared) = (None, None),
            "clc" => self.carry(Some(false)),
            "sec" => self.carry(Some(true)),
            "sep" | "rep" if *mode == Mode::Imm(Expr::Num(0x20)) => {}
            "nop" | "clv" | "pha" | "phx" | "phy" | "phb" | "pea" => {}
            "bra" | "brl" | "jmp" | "bcc" | "bcs" | "beq" | "bne" | "bmi" | "bpl" | "bvc" | "bvs" => {}
            // Arithmetic has its own words, $18 to $1F.
            "jsl" if matches!(mode, Mode::Label(l) if l.starts_with("lcc_") && !l.starts_with("lcc_jslr10")) => {
                let mut dp = self.dp;
                dp[0x18 / 2..0x20 / 2].fill(0xffff);
                *self = Known { dp, ..NOTHING };
            }
            // Calls and all that is not in the list.
            _ => *self = NOTHING,
        }
    }

    /// A conditional branch was, or was not, taken.
    fn went(&mut self, mnem: &str, taken: bool) {
        // (And so is the word it is equal to.)
        let at_most = |k: &mut Known, r: Reg, n: u16| {
            *k.reg(r) = (*k.reg(r)).min(n);
            if let Some(w) = k.same[r as usize].and_then(|d| k.dp.get_mut(d as usize / 2)) {
                *w = (*w).min(n);
            }
        };
        let below = |k: &mut Known| {
            if let Some((r, n)) = k.compared {
                at_most(k, r, n.saturating_sub(1));
            }
        };
        match (mnem, taken) {
            ("bcc", true) | ("bcs", false) => {
                below(self);
                self.carry = [true, false];
            }
            ("bcc", false) | ("bcs", true) => self.carry = [false, true],
            ("beq", true) | ("bne", false) => match (self.compared, self.flags) {
                (Some((r, n)), _) => {
                    at_most(self, r, n);
                    self.carry = [false, true];
                }
                (None, Some(r)) => at_most(self, r, 0),
                _ => {}
            },
            ("bpl", true) | ("bmi", false) => {
                if let Some(r) = self.flags {
                    at_most(self, r, 0x7fff);
                }
            }
            _ => {}
        }
    }
}

/// What is known before each line; None where nothing gets to.
fn known(lines: &[Line], narrow: &[bool]) -> Vec<Option<Known>> {
    let labels: HashMap<String, usize> =
        lines.iter().enumerate().filter_map(|(k, l)| if let Line::Label(n) = l { Some((n.clone(), k)) } else { None }).collect();
    let mut at: Vec<Option<Known>> = vec![None; lines.len()];
    let mut visits = vec![0u32; lines.len()];
    let Some(first) = at.first_mut() else { return at };
    *first = Some(NOTHING);
    // Code that is entered from elsewhere: by tables, or by name.
    let tables = lines.iter().any(|l| matches!(l, Line::Raw(_) | Line::Data(..)));
    let mut todo: std::collections::BTreeSet<usize> = [0].into();
    for (n, &k) in &labels {
        if tables || !n.starts_with("__") {
            at[k] = Some(NOTHING);
            todo.insert(k);
        }
    }
    while let Some(k) = todo.pop_first() {
        let mut now = at[k].clone().unwrap();
        let mut branch = None;
        if let Line::Inst { mnem, mode, .. } = &lines[k] {
            now.step(mnem, mode, narrow[k]);
            if crate::asm::is_cond_branch(mnem) {
                branch = Some(*mnem);
            }
        }
        let Some(to) = next(lines, &labels, k) else { continue };
        for (which, j) in to.into_iter().enumerate() {
            let mut then = now.clone();
            if let Some(m) = branch {
                then.went(m, which == 1);
            }
            let changed = match &mut at[j] {
                Some(old) => old.meet(&then, visits[j] > 3),
                none => {
                    *none = Some(then);
                    true
                }
            };
            if changed {
                visits[j] += 1;
                todo.insert(j);
            }
        }
    }
    at
}

/// Takes out what the values make needless; true if there was something.
/// `free`: N and Z, and V, are read by nobody after the line.
pub fn use_bounds(lines: &mut Vec<Line>, narrow: &[bool], free: &dyn Fn(usize) -> (bool, bool)) -> bool {
    let at = known(lines, narrow);
    let mut gone = vec![false; lines.len()];
    let mut later = vec![];
    for k in 0..lines.len() {
        let Some(now) = &at[k] else { continue };
        let Line::Inst { mnem, mode, .. } = &lines[k] else { continue };
        match (*mnem, mode) {
            ("clc", _) if !now.carry[1] => gone[k] = true,
            ("sec", _) if !now.carry[0] => gone[k] = true,
            // The carry is the other way: one less to add or to subtract.
            ("clc" | "sec", _) if now.carry[0] != now.carry[1] => {
                let with = if *mnem == "clc" { "adc" } else { "sbc" };
                let (wide, no_v) = (k + 1 < lines.len() && !narrow[k + 1], k + 1 < lines.len() && free(k + 1).1);
                if let Some(Line::Inst { mnem: m, mode: Mode::Imm(e), .. }) = lines.get_mut(k + 1) {
                    match e {
                        Expr::Num(n) if *m == with && wide && !matches!(*n & 0xffff, 0 | 0x8000) => *n = (*n & 0xffff) - 1,
                        Expr::Sym(_, o) if *m == with && wide && no_v => *o -= 1,
                        _ => continue,
                    }
                    gone[k] = true;
                }
            }
            ("and", Mode::Imm(Expr::Num(n))) if !narrow[k] && now.a & !(*n as u16) == 0 && fill(*n as u16) == *n as u16 => {
                if now.flags == Some(Reg::A) {
                    gone[k] = true;
                } else if free(k).0 {
                    later.push(k);
                }
            }
            _ => {}
        }
    }
    // (Those set flags that others above may count on: only by themselves.)
    if !gone.contains(&true) {
        later.into_iter().for_each(|k| gone[k] = true);
    }
    if !gone.contains(&true) {
        return false;
    }
    let mut k = 0;
    lines.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(mnem: &'static str, mode: Mode) -> Line {
        Line::inst(mnem, mode)
    }

    fn num(n: i64) -> Mode {
        Mode::Imm(Expr::Num(n))
    }

    fn to(l: &str) -> Mode {
        Mode::Label(l.into())
    }

    /// What is left, with N, Z and V read by nobody.
    fn left(mut lines: Vec<Line>) -> String {
        let narrow = vec![false; lines.len()];
        use_bounds(&mut lines, &narrow, &|_| (true, true));
        let text = |l: &Line| match l {
            Line::Inst { mnem, mode: Mode::Imm(Expr::Num(n)), .. } => format!("{mnem} #{n}"),
            Line::Inst { mnem, .. } => mnem.to_string(),
            Line::Label(l) => format!("{l}:"),
            _ => unreachable!(),
        };
        lines.iter().map(text).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn small_numbers_leave_the_carry_clear() {
        let double =
            |most| vec![i("lda", Mode::Dp(0)), i("and", num(most)), i("asl", Mode::Acc), i("clc", Mode::Implied), i("adc", num(5)), i("rtl", Mode::Implied)];
        assert_eq!(left(double(0x7fff)), "lda and #32767 asl adc #5 rtl");
        assert_eq!(left(double(0xffff)), "lda asl clc adc #5 rtl");
        assert_eq!(left(double(0xff)), "lda and #255 asl adc #5 rtl");
    }

    #[test]
    fn a_branch_tells_the_carry() {
        let after = |b, k| {
            vec![
                i("lda", Mode::Dp(0)),
                i("cmp", num(9)),
                i(b, to("__a")),
                i("clc", Mode::Implied),
                i("adc", num(k)),
                Line::Label("__a".into()),
                i("rtl", Mode::Implied),
            ]
        };
        assert_eq!(left(after("bcs", 5)), "lda cmp #9 bcs adc #5 __a: rtl");
        assert_eq!(left(after("bcc", 5)), "lda cmp #9 bcc adc #4 __a: rtl");
        // Nothing is one less than 0 with the same carry after it.
        assert_eq!(left(after("bcc", 0)), "lda cmp #9 bcc clc adc #0 __a: rtl");
        assert_eq!(left(after("beq", 5)), "lda cmp #9 beq clc adc #5 __a: rtl");
    }

    #[test]
    fn bounds_go_around_loops_and_not_past_entries() {
        let count = |label: &str, step: Line| {
            vec![
                i("lda", num(0)),
                i("sta", Mode::Dp(2)),
                Line::Label(label.into()),
                i("lda", Mode::Dp(2)),
                i("and", num(0xff)),
                step,
                i("sta", Mode::Dp(2)),
                i("cmp", num(12)),
                i("bcc", to(label)),
                i("rtl", Mode::Implied),
            ]
        };
        let kept = "lda #0 sta __l: lda and #255 inc sta cmp #12 bcc rtl";
        assert_eq!(left(count("__l", i("inc", Mode::Acc))), kept.replace("and #255 ", ""));
        assert_eq!(left(count("lcb_f", i("inc", Mode::Acc))), kept.replace("__l", "lcb_f"));
        // Whatever came of the step, only below 12 it goes on; a sign tells less.
        let unknown = || i("eor", Mode::Abs(Expr::Sym("v".into(), 0)));
        assert_eq!(left(count("__l", unknown())), kept.replace("and #255 inc", "eor"));
        let mut signed = count("__l", unknown());
        signed[8] = i("bmi", to("__l"));
        assert_eq!(left(signed), kept.replace("inc", "eor").replace("bcc", "bmi"));
    }
}
