//! Copies of short blocks in the place of jumps to them.
//!
//! A branch reaches 127 bytes. `if (skip) continue;` at the top of a longer
//! loop is a branch around a `jmp` to the step of the loop, and the step ends
//! in another `jmp` to the top. With the step and its test copied to where the
//! first `jmp` was, the top is in reach and neither is left on that path.

use crate::asm::{invert_branch, is_cond_branch, size, Line, Mode};
use std::collections::HashMap;

/// The longest block to copy, in bytes, and how much a function may grow.
const LONGEST: u32 = 20;
const GROWTH: u32 = 8;

fn jump(l: &Line) -> Option<&String> {
    match l {
        Line::Inst { mnem: "jmp" | "bra", mode: Mode::Label(t), .. } => Some(t),
        _ => None,
    }
}

fn bytes(l: &Line) -> u32 {
    match l {
        Line::Inst { mnem, mode, wide_imm, .. } => size(mnem, mode, *wide_imm),
        Line::Data(_, n) => *n,
        _ => 0,
    }
}

/// The instructions from line `from` to where control may go elsewhere, and
/// what then follows; `None` if they are too long.
struct Block {
    code: Vec<Line>,
    bytes: u32,
    end: usize,
    /// A condition and where it leads to.
    branch: Option<(&'static str, String)>,
    /// The line that comes next otherwise.
    then: Option<Then>,
}

enum Then {
    Line(usize),
    Label(String),
}

fn block(lines: &[Line], from: usize) -> Option<Block> {
    let mut b = Block { code: vec![], bytes: 0, end: from, branch: None, then: None };
    for k in from..lines.len() {
        b.end = k;
        let Line::Inst { mnem, mode, .. } = &lines[k] else {
            match lines[k] {
                Line::Label(_) | Line::Comment(_) => continue,
                _ => return None,
            }
        };
        if let Some(t) = jump(&lines[k]) {
            b.then = Some(Then::Label(t.clone()));
            return Some(b);
        }
        if is_cond_branch(mnem) {
            let Mode::Label(t) = mode else { return None };
            // Around a jump: as it was before it got too long.
            if let (Some(far), Some(Line::Label(l))) = (lines.get(k + 1).and_then(jump), lines.get(k + 2)) {
                if l == t {
                    b.branch = Some((invert_branch(mnem), far.clone()));
                    b.then = Some(Then::Line(k + 2));
                    b.end = k + 1;
                    return Some(b);
                }
            }
            b.branch = Some((mnem, t.clone()));
            b.then = Some(Then::Line(k + 1));
            return Some(b);
        }
        b.code.push(lines[k].clone());
        b.bytes += bytes(&lines[k]);
        if matches!(*mnem, "rtl" | "rts" | "rti") {
            return Some(b);
        }
        if b.bytes > LONGEST || matches!(*mnem, "jmp" | "jml" | "jsl" | "jsr" | "mvn" | "mvp") {
            return None;
        }
    }
    None
}

/// Puts copies in the place of jumps. True if there were any: branches may
/// be out of reach then.
pub fn copy_blocks(lines: &mut Vec<Line>, fresh: &mut u32) -> bool {
    let at: HashMap<&String, usize> = lines.iter().enumerate().filter_map(|(k, l)| if let Line::Label(n) = l { Some((n, k)) } else { None }).collect();
    let mut total = 0;
    let place: Vec<u32> = lines.iter().map(|l| (total, total += bytes(l)).0).collect();
    let mut left = total / GROWTH + LONGEST;
    let mut name = || {
        *fresh += 1;
        format!("__lr{fresh}")
    };
    let mut new: HashMap<usize, Vec<Line>> = HashMap::new();
    let mut labels: HashMap<usize, String> = HashMap::new();
    // The copy of each block: its label and address.
    let mut copy: HashMap<usize, (String, u32)> = HashMap::new();
    for (k, l) in lines.iter().enumerate() {
        let Some(&to) = jump(l).and_then(|t| at.get(t)) else { continue };
        let Some(b) = block(lines, to) else { continue };
        let far = to > k && matches!(l, Line::Inst { mnem: "jmp", .. });
        if let (Some((name, there)), true) = (copy.get(&to), far) {
            if place[k] - there < 100 {
                // `bcs + / jmp block / +` is a branch to the copy.
                match (&lines[k - 1], lines.get(k + 1)) {
                    (Line::Inst { mnem, mode: Mode::Label(over), .. }, Some(Line::Label(l))) if is_cond_branch(mnem) && l == over => {
                        new.insert(k - 1, vec![Line::inst(invert_branch(mnem), Mode::Label(name.clone()))]);
                        new.insert(k, vec![]);
                    }
                    _ => _ = new.insert(k, vec![Line::inst("bra", Mode::Label(name.clone()))]),
                }
                continue;
            }
        }
        // Back to where a branch from here reaches: a loop.
        let reach = |t: &String| at.get(t).is_some_and(|&t| t < k && place[k] + b.bytes - place[t] < 120);
        let repeats = b.branch.as_ref().is_some_and(|(_, t)| reach(t)) || matches!(&b.then, Some(Then::Label(t)) if reach(t));
        let short = b.branch.is_none() && b.then.is_none() && b.bytes <= 3;
        if !(repeats && far || short) || b.bytes + 5 > left || (to..=b.end).contains(&k) {
            continue;
        }
        left -= b.bytes + 5;
        let mut code = b.code;
        if repeats {
            let label = name();
            code.insert(0, Line::Label(label.clone()));
            copy.insert(to, (label, place[k]));
        }
        if let Some((c, t)) = b.branch {
            code.push(Line::inst(c, Mode::Label(t)));
        }
        match b.then {
            Some(Then::Label(t)) => code.push(Line::inst("jmp", Mode::Label(t))),
            Some(Then::Line(n)) => code.push(Line::inst("jmp", Mode::Label(labels.entry(n).or_insert_with(&mut name).clone()))),
            None => {}
        }
        new.insert(k, code);
    }
    if new.is_empty() {
        return false;
    }
    let mut out = Vec::with_capacity(lines.len() + 64);
    for (k, l) in std::mem::take(lines).into_iter().enumerate() {
        if let Some(n) = labels.remove(&k) {
            out.push(Line::Label(n));
        }
        match new.remove(&k) {
            Some(code) => out.extend(code),
            None => out.push(l),
        }
    }
    out.extend(labels.into_values().map(Line::Label));
    *lines = out;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asm::{print_line, relax_branches, Expr};

    fn to(mnem: &'static str, l: &str) -> Line {
        Line::inst(mnem, Mode::Label(l.into()))
    }

    /// A loop that skips to its step from two places.
    fn lines(body: usize) -> Vec<Line> {
        let mut v = vec![Line::Label("top".into()), Line::inst("lda", Mode::Dp(0)), to("beq", "step")];
        v.extend(vec![Line::inst("inc", Mode::Dp(2)); 4]);
        v.push(to("bcs", "step"));
        v.extend(vec![Line::inst("inc", Mode::Dp(4)); body]);
        v.extend([Line::Label("step".into()), Line::inst("inc", Mode::Dp(0)), Line::inst("cmp", Mode::Imm(Expr::Num(6))), to("bcc", "top")]);
        v.push(Line::inst("rtl", Mode::Implied));
        v
    }

    fn text(mut v: Vec<Line>) -> (String, bool) {
        let mut fresh = 0;
        relax_branches(&mut v, &mut fresh);
        let did = copy_blocks(&mut v, &mut fresh);
        relax_branches(&mut v, &mut fresh);
        let mut s = String::new();
        v.iter().filter(|l| !matches!(l, Line::Inst { mode: Mode::Dp(4), .. })).for_each(|l| print_line(l, &mut s));
        (s.replace("  ", ""), did)
    }

    #[test]
    fn a_short_loop_stays() {
        assert!(!text(lines(10)).1);
    }

    #[test]
    fn the_step_of_a_long_loop_is_copied_once() {
        let (s, did) = text(lines(100));
        assert!(did);
        // The first way to the step has its copy and goes back at once; the
        // second one branches to the copy.
        let start = "top:\nlda.b $00\nbne __lr1\n__lr4:\ninc.b $00\ncmp.w #$6\nbcc top\njmp.w __lr5\n__lr1:\n";
        assert!(s.starts_with(start), "{s}");
        assert!(s.contains("bcs __lr4\n"), "{s}");
        assert_eq!(s.matches("cmp.w").count(), 2, "{s}");
        // What followed the step still does.
        assert!(s.ends_with("__lr5:\n__lr3:\nrtl\n"), "{s}");
    }
}
