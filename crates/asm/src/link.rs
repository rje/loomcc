//! Sections to a ROM.

use crate::assemble::call;
use crate::expr::{binary, unary, unhide, whole, Expr};
use crate::*;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug)]
pub struct Rom {
    pub bytes: Vec<u8>,
    /// Address and name, in order.
    pub symbols: Vec<(u32, String)>,
    /// Bytes used in each bank of the ROM, and of $7E and $7F.
    pub used: BTreeMap<u32, u32>,
    pub code: Vec<Code>,
}

/// The code of a section.
#[derive(Debug)]
pub struct Code {
    /// Its address, and where it is in the ROM and in its bank.
    pub address: u32,
    pub offset: u32,
    pub in_bank: u32,
    /// Where labels and instructions are from its start on, in order.
    pub labels: Vec<(u32, String)>,
    pub instructions: Vec<u32>,
}

/// How to link; only tests want anything but the default.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Where each section goes, in the order of the objects; those with
    /// `None` are left out.
    pub places: Option<Vec<Option<u32>>>,
    pub keep_all: bool,
    /// Make the ROM as big as it has to be, up to this many banks, and say so
    /// in its header.
    pub grow: Option<u32>,
    /// This many objects at the end are a library: a label that another file
    /// has too counts there, and is no mistake.
    pub library: usize,
}

/// Free stretches of one bank: start and end, in order.
type Gaps = Vec<(u32, u32)>;

/// A section as a node: which object it is from.
struct Node {
    object: usize,
    section: Section,
    /// Bank and address, once it has them.
    place: Option<(u32, u32)>,
    /// Sections glued behind this one.
    tail: Vec<usize>,
    live: bool,
}

struct Linker<'a> {
    objects: &'a [Object],
    nodes: Vec<Node>,
    /// Global labels: node and offset.
    labels: HashMap<String, (usize, u32)>,
    errors: Vec<Error>,
    /// A bigger ROM would have had room.
    full: bool,
}

fn error(at: Option<&At>, text: String) -> Error {
    Error { at: at.cloned(), text, section: None }
}

pub fn link(objects: &[Object], options: &Options) -> Result<Rom, Vec<Error>> {
    let Some(mut map) = objects.iter().find_map(|o| o.map.clone()) else {
        return Err(vec![error(None, "no file has a memory map (.memorymap)".into())]);
    };
    let mut l = Linker { objects, nodes: vec![], labels: HashMap::new(), errors: vec![], full: false };
    if map.bank_size == 0 || map.slots.get(map.default_slot as usize).copied().flatten().is_none() {
        return Err(vec![error(None, "the memory map has no size of a bank (.rombanksize) or no default slot".into())]);
    }
    l.collect(options);
    l.mark(options);
    let most = options.grow.unwrap_or(0);
    if most > 0 {
        map.banks = (0x20000 / map.bank_size).max(1);
    }
    match &options.places {
        Some(p) => l.place_as(p),
        None => {
            let known = l.errors.len();
            l.place(&map);
            while l.full && map.banks < most {
                map.banks *= 2;
                l.full = false;
                l.errors.truncate(known);
                l.place(&map);
            }
        }
    }
    if !l.errors.is_empty() {
        return Err(l.errors);
    }
    let rom = l.write(&map, most > 0);
    match l.errors.is_empty() {
        true => Ok(rom),
        false => Err(l.errors),
    }
}

impl Linker<'_> {
    fn collect(&mut self, options: &Options) {
        let own = self.objects.len().saturating_sub(options.library);
        for (o, object) in self.objects.iter().enumerate() {
            for s in &object.sections {
                self.nodes.push(Node { object: o, section: s.clone(), place: None, tail: vec![], live: false });
            }
        }
        for k in 0..self.nodes.len() {
            let labels = &self.nodes[k].section.labels;
            let mut names = HashSet::new();
            if let Some((twice, _)) = labels.iter().find(|l| !names.insert(&l.0)) {
                self.errors.push(error(Some(&self.nodes[k].section.at), format!("this section has two labels '{}'", unhide(twice))));
            }
            for (name, at) in labels {
                let (first, _) = *self.labels.entry(name.clone()).or_insert((k, *at));
                let (a, b) = (&self.nodes[first], &self.nodes[k]);
                // (A file may be included twice.)
                if first != k && b.object < own && a.section.at != b.section.at {
                    let text = format!("'{}' is in {} too, line {}", unhide(name), a.section.at.file, a.section.at.line);
                    self.errors.push(error(Some(&b.section.at), text));
                }
            }
        }
        let by_name: HashMap<String, usize> =
            self.nodes.iter().enumerate().rev().filter(|(_, n)| n.section.append_to.is_none()).map(|(k, n)| (n.section.name.clone(), k)).collect();
        for k in 0..self.nodes.len() {
            let Some(to) = self.nodes[k].section.append_to.clone() else { continue };
            match by_name.get(&to) {
                Some(&t) => self.nodes[t].tail.push(k),
                None => self.errors.push(error(Some(&self.nodes[k].section.at), format!("there is no section {to:?} to append to"))),
            }
        }
    }

    fn section_label(&self, name: &str) -> Option<(usize, bool)> {
        let (name, end) = match name.strip_prefix("SECTIONSTART_") {
            Some(n) => (n, false),
            None => (name.strip_prefix("SECTIONEND_")?, true),
        };
        let k = self.nodes.iter().position(|n| n.section.name == name && n.section.append_to.is_none())?;
        Some((k, end))
    }

    /// Finds the sections that something in use names.
    fn mark(&mut self, options: &Options) {
        let mut work: Vec<usize> = vec![];
        for (k, n) in self.nodes.iter().enumerate() {
            let s = &n.section;
            if s.keep || options.keep_all || matches!(s.kind, Kind::Force) || s.fixed {
                work.push(k);
            }
        }
        for (o, object) in self.objects.iter().enumerate() {
            for (_, e, _) in &object.header.vectors {
                self.names(o, None, e, &mut work, 0);
            }
        }
        while let Some(k) = work.pop() {
            if std::mem::replace(&mut self.nodes[k].live, true) {
                continue;
            }
            let n = &self.nodes[k];
            let mut more = n.tail.clone();
            if let Some(to) = &n.section.append_to {
                more.extend(self.nodes.iter().position(|x| x.section.name == *to && x.section.append_to.is_none()));
            }
            for f in &n.section.fixups {
                self.names(n.object, Some(k), &f.expr, &mut more, 0);
            }
            work.extend(more);
        }
    }

    fn names(&self, object: usize, within: Option<usize>, e: &Expr, out: &mut Vec<usize>, depth: u32) {
        if depth > 100 {
            return;
        }
        match e {
            Expr::Name(n) => {
                if within.is_some_and(|k| self.nodes[k].section.locals.contains_key(n)) {
                } else if let Some((k, _)) = self.labels.get(n) {
                    out.push(*k);
                } else if let Some((k, _)) = self.section_label(n) {
                    out.push(k);
                } else if let Some(d) = self.define(object, n) {
                    self.names(object, within, d, out, depth + 1);
                }
            }
            Expr::Un(_, a) => self.names(object, within, a, out, depth + 1),
            Expr::Bin(_, a, b) => {
                self.names(object, within, a, out, depth + 1);
                self.names(object, within, b, out, depth + 1);
            }
            Expr::Call(_, a) => a.iter().for_each(|a| self.names(object, within, a, out, depth + 1)),
            _ => {}
        }
    }

    fn define(&self, object: usize, name: &str) -> Option<&Expr> {
        self.objects[object].defines.get(name).or_else(|| self.objects.iter().find_map(|o| o.defines.get(name)))
    }

    fn place_as(&mut self, places: &[Option<u32>]) {
        for (n, p) in self.nodes.iter_mut().zip(places) {
            n.live = p.is_some();
            n.place = p.map(|p| (p >> 16, p & 0xffff));
        }
        // What has no name of its own is behind what it is appended to.
        for k in 0..self.nodes.len() {
            let Some((bank, mut at)) = self.nodes[k].place.filter(|_| self.nodes[k].section.append_to.is_none()) else { continue };
            at += self.nodes[k].section.size;
            for t in self.nodes[k].tail.clone() {
                if self.nodes[t].place.is_none() {
                    self.nodes[t].place = Some((bank, at));
                }
                at += self.nodes[t].section.size;
            }
        }
    }

    /// All bytes of a section and what is glued to it.
    fn extent(&self, k: usize) -> u32 {
        let n = &self.nodes[k];
        n.section.size + n.tail.iter().map(|t| self.extent(*t)).sum::<u32>()
    }

    fn set_place(&mut self, k: usize, bank: u32, mut at: u32) -> u32 {
        self.nodes[k].place = Some((bank, at));
        at += self.nodes[k].section.size;
        for t in self.nodes[k].tail.clone() {
            at = self.set_place(t, bank, at);
        }
        at
    }

    fn place(&mut self, map: &Map) {
        let slot = |n: Option<u32>| map.slots.get(n.unwrap_or(map.default_slot) as usize).copied().flatten();
        let Some((rom_start, _)) = slot(None) else { return };
        // The header and the vectors of bank 0.
        let mut rom: Vec<Gaps> =
            (0..map.banks).map(|b| if b == 0 { header_gaps(map, rom_start) } else { vec![(rom_start, rom_start + map.bank_size)] }).collect();
        let mut ram: BTreeMap<u32, Gaps> = BTreeMap::new();
        let mut order: Vec<usize> = (0..self.nodes.len()).filter(|k| self.nodes[*k].live && self.nodes[*k].section.append_to.is_none()).collect();
        // What has the least choice comes first, then the biggest.
        let rank = |s: &Section| match (s.kind, s.fixed) {
            (Kind::Force, _) | (Kind::Ram, true) => 0,
            (Kind::Ram, _) if s.absolute || s.org > 0 => 1,
            (Kind::SemiFree, _) => 1,
            (Kind::Free | Kind::Ram, _) => 2,
            (Kind::SuperFree, _) => 3,
        };
        order.sort_by_key(|k| {
            let s = &self.nodes[*k].section;
            (rank(s), std::cmp::Reverse(s.priority), std::cmp::Reverse(self.extent(*k)))
        });
        for k in order {
            let size = self.extent(k);
            let s = &self.nodes[k].section;
            let Some((start, length)) = slot(s.slot) else {
                self.errors.push(error(Some(&s.at), format!("there is no slot {}", s.slot.unwrap_or(0))));
                continue;
            };
            let first = if s.absolute { s.org } else { start + s.org };
            let (align, fixed, kind, bank, at) = (s.align, s.fixed, s.kind, s.bank, s.at.clone());
            let found = if kind == Kind::Ram {
                // Low RAM is also at the start of bank $7E.
                let (real, first, end) = (if bank == 0 { 0x7e } else { bank }, first, start + length);
                let gaps = ram.entry(real).or_insert_with(|| vec![(0, 0x10000)]);
                take(gaps, first, end, size, align, kind, fixed).map(|a| (bank, a))
            } else {
                let banks: Vec<u32> = if kind == Kind::SuperFree { (0..map.banks).rev().collect() } else { vec![bank] };
                // The fullest bank that has room for it.
                let room = |b: &u32| rom.get(*b as usize).map_or(0, |g| g.iter().map(|(a, b)| b - a).sum::<u32>());
                let mut banks: Vec<(u32, u32)> = banks.into_iter().map(|b| (room(&b), b)).collect();
                banks.sort_unstable();
                banks.into_iter().find_map(|(_, b)| take(rom.get_mut(b as usize)?, first, rom_start + map.bank_size, size, align, kind, fixed).map(|a| (b, a)))
            };
            match found {
                Some((b, a)) => _ = self.set_place(k, b, a),
                None => {
                    self.full |= kind != Kind::Ram;
                    let (name, where_) = (&self.nodes[k].section.name, if kind == Kind::Ram { "RAM" } else { "ROM" });
                    self.errors.push(error(Some(&at), format!("no room in {where_} for section {name:?} ({size} bytes)")));
                }
            }
        }
    }

    /// The bank and address of a label, as one number.
    fn address(&self, k: usize, offset: u32) -> Option<f64> {
        let n = &self.nodes[k];
        n.place.map(|(bank, at)| (((bank + n.section.base) << 16) + at + offset) as f64)
    }

    fn eval(&self, object: usize, within: Option<usize>, e: &Expr) -> Result<i64, String> {
        self.eval_at(object, within, e, 0).map(whole)
    }

    fn eval_at(&self, object: usize, within: Option<usize>, e: &Expr, depth: u32) -> Result<f64, String> {
        if depth > 100 {
            return Err("a definition that needs itself".into());
        }
        let sub = |e: &Expr| self.eval_at(object, within, e, depth + 1);
        match e {
            Expr::Num(n) => Ok(*n),
            Expr::Str(s) if s.len() == 1 => Ok(s.as_bytes()[0] as f64),
            Expr::Str(_) => Err("a string is not a number".into()),
            Expr::Name(n) => {
                if let Some((k, at)) = within.and_then(|k| self.nodes[k].section.locals.get(n).map(|at| (k, *at))) {
                    return self.address(k, at).ok_or(format!("{n} is in a section that was left out"));
                }
                if let Some((k, at)) = self.labels.get(n) {
                    return self.address(*k, *at).ok_or(format!("{n} is in a section that was left out"));
                }
                if let Some((k, end)) = self.section_label(n) {
                    return self.address(k, if end { self.extent(k) } else { 0 }).ok_or(format!("{n} was left out"));
                }
                match self.define(object, n) {
                    Some(d) => sub(d),
                    None => Err(format!("'{}' is not defined anywhere", unhide(n.split('#').next().unwrap_or(n)))),
                }
            }
            Expr::Call(n, a) => sub(&call(&self.objects[object].functions, n, a)?),
            Expr::Un(op, a) => Ok(unary(*op, sub(a)?)),
            Expr::Bin(op, a, b) => binary(*op, sub(a)?, sub(b)?),
        }
    }

    fn write(&mut self, map: &Map, sized: bool) -> Rom {
        let fill = self.objects.iter().map(|o| o.fill).max().unwrap_or(0);
        let start = map.slots[map.default_slot as usize].unwrap().0;
        let mut rom = vec![fill; (map.bank_size * map.banks) as usize];
        let mut used = BTreeMap::new();
        let mut errors = vec![];
        let mut symbols = vec![];
        let mut code = vec![];
        for (k, n) in self.nodes.iter().enumerate() {
            let Some((bank, at)) = n.place else { continue };
            let s = &n.section;
            *used.entry(if s.kind == Kind::Ram && bank == 0 { 0x7e } else { bank + s.base }).or_insert(0) += s.size;
            symbols.extend(s.labels.iter().map(|(l, o)| (((bank + s.base) << 16) + at + o, unhide(l))));
            if s.kind == Kind::Ram {
                continue;
            }
            let mut bytes = s.bytes.clone();
            for f in &s.fixups {
                let v = match self.eval(n.object, Some(k), &f.expr) {
                    Ok(v) => v,
                    Err(e) => {
                        // (Once for each name.)
                        if !errors.iter().any(|x: &Error| x.text == e) {
                            errors.push(Error { section: Some(s.name.clone()), ..error(Some(&f.at), e) });
                        }
                        continue;
                    }
                };
                let here = ((bank + s.base) << 16) + at + f.offset;
                let size = f.kind.size();
                let v = match f.kind {
                    Field::Rel8 | Field::Rel16 => {
                        let d = (v & 0xffff) - (here + size) as i64 % 0x10000;
                        let far = if f.kind == Field::Rel8 { !(-128..128).contains(&d) } else { !(-32768..65536).contains(&d) };
                        if far {
                            errors.push(error(Some(&f.at), format!("a branch over {d} bytes: only -128 to 127 are possible")));
                        }
                        d
                    }
                    // A label is an address of three bytes: the low two
                    // are its place in the bank.
                    Field::Byte if !(-128..256).contains(&v) && (v & 0xffff) > 0xff => {
                        errors.push(error(Some(&f.at), format!("the address ${:04x} does not fit in a byte: `.w` after it makes it a word", v & 0xffff)));
                        v
                    }
                    _ => v,
                };
                bytes[f.offset as usize..(f.offset + size) as usize].copy_from_slice(&v.to_le_bytes()[..size as usize]);
            }
            let to = (bank * map.bank_size + at - start) as usize;
            if !s.instructions.is_empty() {
                let mut labels: Vec<_> = s.labels.iter().map(|(l, o)| (*o, unhide(l))).collect();
                labels.sort_by_key(|l| l.0);
                code.push(Code { address: ((bank + s.base) << 16) + at, offset: to as u32, in_bank: at - start, labels, instructions: s.instructions.clone() });
            }
            match rom.get_mut(to..to + bytes.len()) {
                Some(place) => place.copy_from_slice(&bytes),
                None => errors.push(error(Some(&s.at), format!("section {:?} is outside the ROM", s.name))),
            }
        }
        // (The first file with a header has the say.)
        let mut header = HashSet::new();
        for (o, object) in self.objects.iter().enumerate() {
            let put = |rom: &mut Vec<u8>, at: u32, b: u8| rom[(at - start) as usize] = b;
            for (at, b) in object.header.bytes.iter().filter(|b| !header.contains(&b.0)) {
                put(&mut rom, *at, *b);
            }
            header.extend(object.header.bytes.iter().map(|b| b.0));
            for (at, e, line) in &object.header.vectors {
                match self.eval(o, None, e) {
                    Ok(v) => {
                        put(&mut rom, *at, v as u8);
                        put(&mut rom, at + 1, (v >> 8) as u8);
                    }
                    Err(e) => errors.push(error(Some(line), e)),
                }
            }
        }
        if sized {
            // 2^n KB
            rom[(0xffd7 - start) as usize] = (rom.len() / 1024).next_power_of_two().ilog2() as u8;
        }
        checksum(&mut rom, 0xffdc - start as usize);
        self.errors = errors;
        symbols.sort();
        symbols.dedup();
        Rom { bytes: rom, symbols, used, code }
    }
}

/// The sum of all bytes, and its complement before it.
fn checksum(rom: &mut [u8], at: usize) {
    rom[at..at + 4].copy_from_slice(&[0xff, 0xff, 0, 0]);
    let mut sum: u16 = rom.iter().fold(0, |s, b| s.wrapping_add(*b as u16));
    // A size that is no power of two: the last part counts as often as the
    // cartridge shows it.
    let whole = 1usize << rom.len().ilog2();
    let rest = rom.len() - whole;
    if let Some(times) = whole.checked_div(rest) {
        let part: u16 = rom[whole..].iter().fold(0, |s, b| s.wrapping_add(*b as u16));
        sum = sum.wrapping_add(part.wrapping_mul((times - 1) as u16));
    }
    rom[at..at + 2].copy_from_slice(&(!sum).to_le_bytes());
    rom[at + 2..at + 4].copy_from_slice(&sum.to_le_bytes());
}

/// Bank 0 without $FFB0-$FFFF.
fn header_gaps(map: &Map, start: u32) -> Gaps {
    vec![(start, (start + map.bank_size).min(0xffb0))]
}

/// Takes the smallest stretch with room for `size` bytes between two addresses,
/// or, for a `semifree` section, the first.
fn take(gaps: &mut Gaps, first: u32, end: u32, size: u32, align: u32, how: Kind, fixed: bool) -> Option<u32> {
    let fit = |&(a, b): &(u32, u32)| {
        let at = a.max(first).next_multiple_of(align);
        let ok = at + size <= b.min(end) && (!fixed || at == first);
        ok.then_some(at)
    };
    let (k, at) =
        gaps.iter()
            .enumerate()
            .filter_map(|(k, g)| Some((k, fit(g)?)))
            .min_by_key(|(k, at)| if how == Kind::SemiFree { *at } else { gaps[*k].1 - gaps[*k].0 })?;
    let (a, b) = gaps[k];
    gaps.splice(k..=k, [(a, at), (at + size, b)].into_iter().filter(|(a, b)| a < b));
    Some(at)
}

impl Rom {
    /// The symbols as wlalink writes them, for debuggers and loomcc-emu.
    pub fn symbol_file(&self) -> String {
        let mut s = String::from("; written by loomcc\n[labels]\n");
        for (a, n) in &self.symbols {
            s.push_str(&format!("{:02x}:{:04x} {n}\n", a >> 16, a & 0xffff));
        }
        s
    }

    /// Which line each instruction comes from, for debuggers, in wlalink's
    /// format (its option `-A`). `line` knows it from a label in front, by the
    /// file's place in `files`: names as they are to be written, and checksums.
    pub fn line_file(&self, files: &[(String, u32)], line: &dyn Fn(&str) -> Option<(usize, u32)>) -> String {
        let mut s = String::from("\n[source files v2]\n");
        for (k, (name, sum)) in files.iter().enumerate() {
            s.push_str(&format!("0001:{:04x} {sum:08x} {name}\n", k + 1));
        }
        s.push_str("\n[addr-to-line mapping v2]\n");
        let mut code: Vec<&Code> = self.code.iter().collect();
        code.sort_by_key(|c| c.offset);
        for c in code {
            let mut labels = c.labels.iter().peekable();
            let mut now = None;
            for i in &c.instructions {
                while let Some((_, l)) = labels.next_if(|l| l.0 <= *i) {
                    now = line(l).or(now);
                }
                if let Some((file, n)) = now {
                    let (at, bank) = ((c.address + i) & 0xffff, c.address >> 16);
                    s.push_str(&format!("{:08x} {bank:02x}:{:04x} {at:04x} 0001:{:04x}:{n:08x}\n", c.offset + i, c.in_bank + i, file + 1));
                }
            }
        }
        s
    }
}
