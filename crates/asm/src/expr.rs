//! Expressions: read once, worked out when what they name is known.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// WLA-DX works with fractions, and drops what is left of one when it
    /// writes a value: `10 / 3 * 3` is 10.
    Num(f64),
    Str(String),
    Name(String),
    /// `name(a, b)`: a function made with `.function`, or a built-in one.
    Call(String, Vec<Expr>),
    Un(Un, Box<Expr>),
    Bin(Bin, Box<Expr>, Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Un {
    Neg,
    Not,
    /// `<x`, `>x`: the low and the high byte.
    Low,
    High,
    /// `:x`
    Bank,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin {
    Mul,
    Div,
    Rem,
    Add,
    Sub,
    Shl,
    Shr,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    /// `a ~ b`
    Xor,
    /// `a ^ b`
    Pow,
    Or,
    AndAlso,
    OrElse,
}

/// The size that `.b`, `.w` or `.l` asks for, in bytes.
pub type Size = Option<u8>;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    /// Punctuation.
    P(&'static str),
}

impl fmt::Display for Tok {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Tok::Num(n) => write!(f, "{n}"),
            Tok::Str(s) => write!(f, "\"{s}\""),
            Tok::Name(s) => write!(f, "{}", unhide(s)),
            Tok::P(s) => write!(f, "{s}"),
        }
    }
}

const PUNCTUATION: [&str; 31] = [
    "<<", ">>", "<=", ">=", "==", "!=", "&&", "||", "#", "(", ")", "[", "]", ",", "+", "-", "*", "/", "&", "|", "^", "~", "<", ">", "!", ":", "%", "=", "{",
    "}", "?",
];

pub fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '_' | '@' | '.')
}

pub fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '.' | HIDDEN..=HIDDEN_END)
}

const HIDDEN: char = '\u{e000}';
const HIDDEN_END: char = '\u{e0ff}';

/// Text put into a name, such as the path of a file: `/` and `-` in it do not
/// end the name.
pub fn hide(text: &str) -> String {
    text.chars().map(|c| if is_name(c) || c as u32 > 0xff { c } else { char::from_u32(HIDDEN as u32 + c as u32).unwrap() }).collect()
}

pub fn unhide(text: &str) -> String {
    text.chars().map(|c| if (HIDDEN..=HIDDEN_END).contains(&c) { (c as u32 - HIDDEN as u32) as u8 as char } else { c }).collect()
}

/// The text of a line, without comments, as tokens.
pub fn tokens(text: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = text.chars().collect();
    let mut out: Vec<Tok> = vec![];
    let mut k = 0;
    while k < c.len() {
        let ch = c[k];
        let run = |from: usize, f: &dyn Fn(char) -> bool| c[from..].iter().take_while(|x| f(**x)).count();
        // `%` is an operator after a value, and starts a number elsewhere.
        let value_before = matches!(out.last(), Some(Tok::Num(_) | Tok::Name(_) | Tok::P(")" | "]")));
        if ch.is_whitespace() {
            k += 1;
        } else if ch == '"' {
            let mut s = String::new();
            k += 1;
            loop {
                match c.get(k) {
                    None => return Err("a string without an end".into()),
                    Some('"') => break,
                    Some('\\') if c.get(k + 1).is_some() => {
                        k += 1;
                        s.push(match c[k] {
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            '0' => '\0',
                            'x' => {
                                let n = run(k + 1, &|x| x.is_ascii_hexdigit()).min(2);
                                let code = radix(&c[k + 1..k + 1 + n], 16)?;
                                k += n;
                                code as u8 as char
                            }
                            x => x,
                        });
                    }
                    Some(x) => s.push(*x),
                }
                k += 1;
            }
            k += 1;
            out.push(Tok::Str(unhide(&s)));
        } else if ch == '\'' && c.get(k + 2) == Some(&'\'') {
            out.push(Tok::Num(c[k + 1] as u32 as f64));
            k += 3;
        } else if ch == '$' && c.get(k + 1).is_some_and(|x| x.is_ascii_hexdigit()) {
            let n = run(k + 1, &|x| x.is_ascii_hexdigit());
            out.push(Tok::Num(radix(&c[k + 1..k + 1 + n], 16)?));
            k += 1 + n;
        } else if ch == '%' && !value_before && matches!(c.get(k + 1), Some('0' | '1')) {
            let n = run(k + 1, &|x| matches!(x, '0' | '1'));
            out.push(Tok::Num(radix(&c[k + 1..k + 1 + n], 2)?));
            k += 1 + n;
        } else if ch.is_ascii_digit() {
            if ch == '0' && c.get(k + 1) == Some(&'b') && matches!(c.get(k + 2), Some('0' | '1')) {
                let n = run(k + 2, &|x| matches!(x, '0' | '1'));
                out.push(Tok::Num(radix(&c[k + 2..k + 2 + n], 2)?));
                k += 2 + n;
                continue;
            }
            if ch == '0' && matches!(c.get(k + 1), Some('x' | 'X')) {
                let n = run(k + 2, &|x| x.is_ascii_hexdigit());
                out.push(Tok::Num(radix(&c[k + 2..k + 2 + n], 16)?));
                k += 2 + n;
                continue;
            }
            // 0FFh is hexadecimal, and 10 is not.
            let hex = run(k, &|x| x.is_ascii_hexdigit());
            if matches!(c.get(k + hex), Some('h' | 'H')) && !c.get(k + hex + 1).is_some_and(|x| is_name(*x)) {
                out.push(Tok::Num(radix(&c[k..k + hex], 16)?));
                k += hex + 1;
                continue;
            }
            let mut n = run(k, &|x| x.is_ascii_digit());
            let whole = radix(&c[k..k + n], 10)?;
            let part = if c.get(k + n) == Some(&'.') { run(k + n + 1, &|x| x.is_ascii_digit()) } else { 0 };
            if part > 0 {
                n += 1 + part;
                let s: String = c[k..k + n].iter().collect();
                out.push(Tok::Num(s.parse().map_err(|_| format!("{s} is not a number"))?));
            } else {
                out.push(Tok::Num(whole));
            }
            k += n;
        } else if is_name_start(ch) {
            let n = run(k, &is_name);
            out.push(Tok::Name(c[k..k + n].iter().collect()));
            k += n;
        } else {
            let two: String = c[k..c.len().min(k + 2)].iter().collect();
            let p = PUNCTUATION.iter().find(|p| **p == two || p.len() == 1 && p.starts_with(ch)).ok_or(format!("a {ch:?} is not expected here"))?;
            out.push(Tok::P(p));
            k += p.len();
        }
    }
    Ok(out)
}

fn radix(c: &[char], radix: u32) -> Result<f64, String> {
    let s: String = c.iter().collect();
    i64::from_str_radix(&s, radix).map(|n| n as f64).map_err(|_| format!("{s} is not a number"))
}

/// Reads tokens one after the other.
pub struct Reader<'a> {
    pub t: &'a [Tok],
    pub at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(t: &'a [Tok]) -> Reader<'a> {
        Reader { t, at: 0 }
    }

    pub fn peek(&self) -> Option<&'a Tok> {
        self.t.get(self.at)
    }

    pub fn token(&mut self) -> Option<&'a Tok> {
        self.at += 1;
        self.t.get(self.at - 1)
    }

    pub fn is(&self, p: &str) -> bool {
        matches!(self.peek(), Some(Tok::P(q)) if *q == p)
    }

    pub fn take(&mut self, p: &str) -> bool {
        let yes = self.is(p);
        self.at += yes as usize;
        yes
    }

    pub fn expect(&mut self, p: &str) -> Result<(), String> {
        match self.take(p) {
            true => Ok(()),
            false => Err(format!("expected {p}, found {}", self.found())),
        }
    }

    pub fn found(&self) -> String {
        self.peek().map_or("the end of the line".into(), |t| t.to_string())
    }

    /// The next word, if it is one, in lower case.
    pub fn word(&mut self) -> Option<String> {
        let Some(Tok::Name(n)) = self.peek() else { return None };
        self.at += 1;
        Some(n.to_ascii_lowercase())
    }

    pub fn take_word(&mut self, w: &str) -> bool {
        let yes = matches!(self.peek(), Some(Tok::Name(n)) if n.eq_ignore_ascii_case(w));
        self.at += yes as usize;
        yes
    }

    /// Between the values of a list: a comma, or nothing but space. False at
    /// the end of it.
    pub fn more(&mut self) -> bool {
        self.take(",");
        !self.done()
    }

    pub fn done(&self) -> bool {
        self.at >= self.t.len()
    }

    pub fn end(&self) -> Result<(), String> {
        match self.done() {
            true => Ok(()),
            false => Err(format!("{} is too much here", self.found())),
        }
    }

    pub fn expr(&mut self) -> Result<Expr, String> {
        Ok(self.sized_expr()?.0)
    }

    /// An expression, and the size that a `.b`, `.w` or `.l` in it asks for.
    pub fn sized_expr(&mut self) -> Result<(Expr, Size), String> {
        let mut size = None;
        let e = self.level(0, &mut size)?;
        Ok((e, size))
    }

    fn operator(&self) -> Option<(Bin, u8)> {
        let Some(Tok::P(p)) = self.peek() else { return None };
        Some(match *p {
            "||" => (Bin::OrElse, 1),
            "&&" => (Bin::AndAlso, 2),
            "|" => (Bin::Or, 3),
            "~" => (Bin::Xor, 4),
            "&" => (Bin::And, 5),
            "==" | "=" => (Bin::Eq, 6),
            "!=" => (Bin::Ne, 6),
            "<" => (Bin::Lt, 7),
            "<=" => (Bin::Le, 7),
            ">" => (Bin::Gt, 7),
            ">=" => (Bin::Ge, 7),
            "<<" => (Bin::Shl, 8),
            ">>" => (Bin::Shr, 8),
            "+" => (Bin::Add, 9),
            "-" => (Bin::Sub, 9),
            "*" => (Bin::Mul, 10),
            "/" => (Bin::Div, 10),
            "#" | "%" => (Bin::Rem, 10),
            "^" => (Bin::Pow, 11),
            _ => return None,
        })
    }

    fn level(&mut self, least: u8, size: &mut Size) -> Result<Expr, String> {
        let mut a = self.unary(size)?;
        while let Some((op, l)) = self.operator().filter(|(_, l)| *l >= least) {
            self.at += 1;
            let b = self.level(l + 1, size)?;
            a = Expr::Bin(op, Box::new(a), Box::new(b));
        }
        Ok(a)
    }

    fn unary(&mut self, size: &mut Size) -> Result<Expr, String> {
        let op = match self.peek() {
            Some(Tok::P("-")) => Un::Neg,
            // (`!` is no other in WLA-DX: `!5` is $fa.)
            Some(Tok::P("~" | "!")) => Un::Not,
            Some(Tok::P("<")) => Un::Low,
            Some(Tok::P(">")) => Un::High,
            Some(Tok::P(":")) => Un::Bank,
            Some(Tok::P("+")) => {
                self.at += 1;
                return self.unary(size);
            }
            _ => return self.primary(size),
        };
        self.at += 1;
        Ok(Expr::Un(op, Box::new(self.unary(size)?)))
    }

    fn primary(&mut self, size: &mut Size) -> Result<Expr, String> {
        let e = match self.peek() {
            Some(Tok::Num(n)) => {
                self.at += 1;
                Expr::Num(*n)
            }
            Some(Tok::Str(s)) => {
                self.at += 1;
                Expr::Str(s.clone())
            }
            Some(Tok::Name(n)) if !n.starts_with('.') || n.len() > 2 => {
                self.at += 1;
                let (base, asked) = split_size(n);
                *size = size.or(asked);
                if self.take("(") {
                    let mut args = vec![];
                    while !self.take(")") {
                        args.push(self.expr()?);
                        if !self.is(")") {
                            self.expect(",")?;
                        }
                    }
                    Expr::Call(base.to_string(), args)
                } else {
                    Expr::Name(base.to_string())
                }
            }
            Some(Tok::P("(")) => {
                self.at += 1;
                let e = self.level(0, size)?;
                self.expect(")")?;
                e
            }
            _ => return Err(format!("expected a value, found {}", self.found())),
        };
        // `$10.w`, `(a+1).b`
        if let Some(Tok::Name(n)) = self.peek() {
            if let ("", Some(asked)) = split_size(n) {
                self.at += 1;
                *size = size.or(Some(asked));
            }
        }
        Ok(e)
    }
}

/// `name.w` is `name`, as a word.
pub fn split_size(n: &str) -> (&str, Size) {
    let b = n.as_bytes();
    if b.len() < 2 || b[b.len() - 2] != b'.' {
        return (n, None);
    }
    let size = match b[b.len() - 1].to_ascii_lowercase() {
        b'b' => 1,
        b'w' => 2,
        b'l' => 3,
        _ => return (n, None),
    };
    (&n[..n.len() - 2], Some(size))
}

/// A value as the whole number that is written.
pub fn whole(x: f64) -> i64 {
    x as i64
}

pub fn unary(op: Un, x: f64) -> f64 {
    let n = whole(x);
    match op {
        Un::Neg => -x,
        Un::Not => !n as f64,
        Un::Low => (n & 0xff) as f64,
        Un::High => (n >> 8 & 0xff) as f64,
        Un::Bank => (n >> 16 & 0xff) as f64,
    }
}

pub fn binary(op: Bin, x: f64, y: f64) -> Result<f64, String> {
    let (a, b) = (whole(x), whole(y));
    let yes = |c: bool| Ok(c as u8 as f64);
    let shift = |f: fn(i64, u32) -> Option<i64>| u32::try_from(b).ok().and_then(|b| f(a, b)).unwrap_or(0) as f64;
    Ok(match op {
        Bin::Mul => x * y,
        Bin::Div if y == 0.0 => return Err("a division by zero".into()),
        Bin::Div => x / y,
        Bin::Rem => a.checked_rem(b).ok_or("a division by zero")? as f64,
        Bin::Pow => x.powf(y),
        Bin::Add => x + y,
        Bin::Sub => x - y,
        Bin::Shl => shift(i64::checked_shl),
        Bin::Shr => shift(i64::checked_shr),
        Bin::Lt => return yes(x < y),
        Bin::Le => return yes(x <= y),
        Bin::Gt => return yes(x > y),
        Bin::Ge => return yes(x >= y),
        Bin::Eq => return yes(x == y),
        Bin::Ne => return yes(x != y),
        Bin::And => (a & b) as f64,
        Bin::Xor => (a ^ b) as f64,
        Bin::Or => (a | b) as f64,
        Bin::AndAlso => return yes(a != 0 && b != 0),
        Bin::OrElse => return yes(a != 0 || b != 0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(e: &Expr) -> f64 {
        match e {
            Expr::Num(n) => *n,
            Expr::Un(op, a) => unary(*op, value(a)),
            Expr::Bin(op, a, b) => binary(*op, value(a), value(b)).unwrap(),
            _ => panic!("{e:?}"),
        }
    }

    fn read(s: &str) -> (i64, Size) {
        let t = tokens(s).unwrap();
        let mut r = Reader::new(&t);
        let (e, z) = r.sized_expr().unwrap();
        r.end().unwrap();
        (whole(value(&e)), z)
    }

    #[test]
    fn values() {
        for (s, v) in [
            ("$1F", 31),
            ("0x1f", 31),
            ("1Fh", 31),
            ("0FFFFh", 65535),
            ("%101", 5),
            ("'A'", 65),
            ("1+2*3", 7),
            ("(1+2)*3", 9),
            ("7%4", 3),
            ("7#4", 3),
            ("-1&$ff", 255),
            ("<$1234", 0x34),
            (">$1234", 0x12),
            (":$7e1234", 0x7e),
            ("1<<4|1", 17),
            ("~0", -1),
            ("5~3", 6),
            ("2^3*2", 16),
            ("10/3*3", 10),
            ("7/2", 3),
            ("1.5*4", 6),
            ("3>=3&&2!=1", 1),
        ] {
            assert_eq!(read(s), (v, None), "{s}");
        }
        assert_eq!(read("$10.w+1"), (17, Some(2)));
        assert_eq!(read("($10+1).l"), (17, Some(3)));
        assert_eq!(split_size("sprites.b"), ("sprites", Some(1)));
        assert_eq!(split_size("objects.1.x"), ("objects.1.x", None));
        assert!(tokens("\"open").is_err());
    }
}
