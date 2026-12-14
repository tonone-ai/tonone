//! Minimal backtracking regex engine with ECMAScript semantics (non-unicode mode,
//! Annex B leniency) over UTF-16 code units. Exists because the hooks load JS
//! regex sources at runtime (warden rules.json) or port JS regex literals
//! verbatim (design-lint), and the plan allows `serde_json` only.
//!
//! Supported: literals, `.`, classes (with `\d\w\s` and ranges), groups
//! (capturing, `(?:)`, named treated as capturing), alternation, greedy and lazy
//! `* + ? {n} {n,} {n,m}`, `^ $ \b \B`, lookahead/lookbehind (positive and
//! negative), backreferences `\1`-`\9`, flag `i`. Not supported (compile error, so
//! the caller drops the rule like a JS SyntaxError would): `m`/`s`/`u`/`y`
//! flags, `\p{..}`, `\k<name>`, inline `(?i)` modifiers.
//! Backtracking is unbounded, same as V8: callers bound their inputs.

use serde_json::Value;

pub type Caps = Vec<Option<(usize, usize)>>;
const INF: u32 = u32::MAX;

#[derive(Debug, Clone)]
enum Item {
    Range(u16, u16),
    Digit(bool), // true = \D
    Word(bool),
    Space(bool),
}

#[derive(Debug)]
struct Class {
    neg: bool,
    items: Vec<Item>,
}

#[derive(Debug)]
enum Node {
    Empty,
    Char(u16),
    Any,
    Class(Class),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Group(Box<Node>, usize),
    Rep { node: Box<Node>, min: u32, max: u32, greedy: bool, lo: usize, hi: usize },
    Bol,
    Eol,
    WordB(bool), // true = \B
    Look { node: Box<Node>, ahead: bool, neg: bool },
    Backref(usize),
}

#[derive(Debug)]
pub struct Regex {
    root: Node,
    ncap: usize,
    icase: bool,
}

// ── helpers shared by the hooks ──────────────────────────────────────────────

pub fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn string_of(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

/// JS `String.prototype.trim` whitespace set (differs from Rust's: U+FEFF in, U+0085 out).
pub fn is_js_space(c: u16) -> bool {
    matches!(
        c,
        9 | 10 | 11 | 12 | 13 | 32 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000 | 0xFEFF
    )
}

pub fn js_trim(s: &str) -> String {
    let u = u16s(s);
    let a = u.iter().position(|&c| !is_js_space(c)).unwrap_or(u.len());
    let b = u.iter().rposition(|&c| !is_js_space(c)).map_or(a, |p| p + 1);
    string_of(&u[a..b])
}

pub fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS `Number.prototype.toString()` for finite doubles.
pub fn num_to_js(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f == 0.0 {
        return "0".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let neg = f < 0.0;
    let e = format!("{:e}", f.abs()); // shortest round-trip digits, d.ddde[-]x
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let n = exp.parse::<i32>().unwrap_or(0) + 1; // decimal point position
    let k = digits.len() as i32;
    let body = if k <= n && n <= 21 {
        format!("{}{}", digits, "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{}", "0".repeat((-n) as usize), digits)
    } else {
        let e = n - 1;
        let sign = if e < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{}e{}{}", digits, sign, e.abs())
        } else {
            format!("{}.{}e{}{}", &digits[..1], &digits[1..], sign, e.abs())
        }
    };
    if neg { format!("-{body}") } else { body }
}

/// JS `String(value)`.
pub fn js_to_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => match n.as_u64() {
                Some(u) => u.to_string(),
                None => num_to_js(n.as_f64().unwrap_or(f64::NAN)),
            },
        },
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_to_string(x) })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// JS `Number.prototype.toFixed` (ties round up, exact decimal expansion).
pub fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() || x.abs() >= 1e21 {
        return num_to_js(x);
    }
    let neg = x < 0.0;
    let s = format!("{:.*}", digits + 80, x.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let keep = &frac[..digits];
    let rest = &frac[digits..];
    let round_up = rest.as_bytes().first().is_some_and(|&b| b >= b'5');
    let mut all: Vec<u8> = format!("{int}{keep}").into_bytes();
    if round_up {
        let mut i = all.len();
        loop {
            if i == 0 {
                all.insert(0, b'1');
                break;
            }
            i -= 1;
            if all[i] == b'9' {
                all[i] = b'0';
            } else {
                all[i] += 1;
                break;
            }
        }
    }
    let all = String::from_utf8(all).unwrap_or_default();
    let split = all.len() - digits;
    let mut out = if digits == 0 { all.clone() } else { format!("{}.{}", &all[..split], &all[split..]) };
    if neg && out.bytes().any(|b| b != b'0' && b != b'.') {
        out.insert(0, '-');
    }
    out
}

/// ES `Canonicalize` for non-unicode `i` mode.
fn canon(c: u16) -> u16 {
    if c < 128 {
        return if (b'a' as u16..=b'z' as u16).contains(&c) { c - 32 } else { c };
    }
    if (0xD800..=0xDFFF).contains(&c) {
        return c;
    }
    let Some(ch) = char::from_u32(c as u32) else { return c };
    let mut up = ch.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) if (u as u32) >= 128 && (u as u32) < 0x10000 => u as u16,
        _ => c,
    }
}

fn is_word(c: u16) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == b'_' as u16)
}

fn is_digit(c: u16) -> bool {
    (b'0' as u16..=b'9' as u16).contains(&c)
}

fn item_matches(it: &Item, c: u16) -> bool {
    match it {
        Item::Range(a, b) => *a <= c && c <= *b,
        Item::Digit(n) => is_digit(c) != *n,
        Item::Word(n) => is_word(c) != *n,
        Item::Space(n) => is_js_space(c) != *n,
    }
}

// ── parser ───────────────────────────────────────────────────────────────────

struct Parser<'a> {
    s: &'a [u16],
    p: usize,
    ncap: usize,
    total: usize,
}

type P<T> = Result<T, ()>;

enum Atom {
    Ch(u16),
    Esc(Item),
}

fn count_groups(s: &[u16]) -> usize {
    let (mut i, mut n, mut in_class) = (0, 0, false);
    while i < s.len() {
        match s[i] {
            0x5C => i += 1,
            0x5B => in_class = true,
            0x5D => in_class = false,
            0x28 if !in_class
                // plain group, or named group `(?<name>` (not lookbehind `(?<=` / `(?<!`)
                && (s.get(i + 1) != Some(&0x3F) || (s.get(i + 2) == Some(&0x3C) && !matches!(s.get(i + 3), Some(0x3D) | Some(0x21)))) => {
                    n += 1;
                }
            _ => {}
        }
        i += 1;
    }
    n
}

impl Parser<'_> {
    fn peek(&self) -> Option<u16> {
        self.s.get(self.p).copied()
    }
    fn at(&self, off: usize) -> Option<u16> {
        self.s.get(self.p + off).copied()
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c as u16) {
            self.p += 1;
            true
        } else {
            false
        }
    }
    fn starts(&self, lit: &str) -> bool {
        lit.bytes().enumerate().all(|(i, b)| self.at(i) == Some(b as u16))
    }

    fn disjunction(&mut self) -> P<Node> {
        let mut alts = vec![self.alternative()?];
        while self.eat(b'|') {
            alts.push(self.alternative()?);
        }
        Ok(if alts.len() == 1 { alts.pop().ok_or(())? } else { Node::Alt(alts) })
    }

    fn alternative(&mut self) -> P<Node> {
        let mut terms = vec![];
        while !matches!(self.peek(), None | Some(0x7C) | Some(0x29)) {
            terms.push(self.term()?);
        }
        Ok(match terms.len() {
            0 => Node::Empty,
            1 => terms.pop().ok_or(())?,
            _ => Node::Seq(terms),
        })
    }

    /// `{n}`, `{n,}`, `{n,m}` starting at `pos`; returns (min, max, end).
    fn braces(&self, pos: usize) -> Option<(u32, u32, usize)> {
        let mut i = pos;
        if self.s.get(i) != Some(&0x7B) {
            return None;
        }
        i += 1;
        let num = |i: &mut usize| -> Option<u32> {
            let st = *i;
            let mut v: u64 = 0;
            while let Some(&c) = self.s.get(*i) {
                if !is_digit(c) {
                    break;
                }
                v = (v * 10 + (c - 48) as u64).min(INF as u64 - 1);
                *i += 1;
            }
            (*i > st).then_some(v as u32)
        };
        let min = num(&mut i)?;
        let max = if self.s.get(i) == Some(&0x2C) {
            i += 1;
            if self.s.get(i) == Some(&0x7D) { INF } else { num(&mut i)? }
        } else {
            min
        };
        (self.s.get(i) == Some(&0x7D)).then_some((min, max, i + 1))
    }

    fn quantifier_ahead(&self) -> bool {
        matches!(self.peek(), Some(0x2A) | Some(0x2B) | Some(0x3F)) || self.braces(self.p).is_some()
    }

    fn term(&mut self) -> P<Node> {
        let c = self.peek().ok_or(())?;
        let assertion = if c == b'^' as u16 {
            self.p += 1;
            Some(Node::Bol)
        } else if c == b'$' as u16 {
            self.p += 1;
            Some(Node::Eol)
        } else if c == 0x5C && matches!(self.at(1), Some(0x62) | Some(0x42)) {
            let neg = self.at(1) == Some(0x42);
            self.p += 2;
            Some(Node::WordB(neg))
        } else if self.starts("(?<=") || self.starts("(?<!") {
            let neg = self.at(3) == Some(b'!' as u16);
            self.p += 4;
            let node = self.disjunction()?;
            if !self.eat(b')') {
                return Err(());
            }
            Some(Node::Look { node: Box::new(node), ahead: false, neg })
        } else {
            None
        };
        if let Some(a) = assertion {
            if self.quantifier_ahead() {
                return Err(());
            }
            return Ok(a);
        }
        let cap_before = self.ncap;
        let atom = if self.starts("(?=") || self.starts("(?!") {
            let neg = self.at(2) == Some(b'!' as u16);
            self.p += 3;
            let node = self.disjunction()?;
            if !self.eat(b')') {
                return Err(());
            }
            Node::Look { node: Box::new(node), ahead: true, neg }
        } else {
            self.atom()?
        };
        let (min, max) = match self.peek() {
            Some(0x2A) => {
                self.p += 1;
                (0, INF)
            }
            Some(0x2B) => {
                self.p += 1;
                (1, INF)
            }
            Some(0x3F) => {
                self.p += 1;
                (0, 1)
            }
            Some(0x7B) => match self.braces(self.p) {
                Some((mn, mx, end)) => {
                    if mn > mx {
                        return Err(());
                    }
                    self.p = end;
                    (mn, mx)
                }
                None => return Ok(atom),
            },
            _ => return Ok(atom),
        };
        let greedy = !self.eat(b'?');
        Ok(Node::Rep { node: Box::new(atom), min, max, greedy, lo: cap_before + 1, hi: self.ncap + 1 })
    }

    fn atom(&mut self) -> P<Node> {
        let c = self.peek().ok_or(())?;
        match c {
            0x28 => {
                self.p += 1;
                if self.starts("?:") {
                    self.p += 2;
                    let n = self.disjunction()?;
                    if !self.eat(b')') {
                        return Err(());
                    }
                    // wrap so a quantifier sees a single node
                    return Ok(Node::Seq(vec![n]));
                }
                if self.starts("?<") {
                    self.p += 2;
                    let mut any = false;
                    while let Some(ch) = self.peek() {
                        self.p += 1;
                        if ch == b'>' as u16 {
                            any = true;
                            break;
                        }
                    }
                    if !any {
                        return Err(());
                    }
                } else if self.peek() == Some(b'?' as u16) {
                    return Err(());
                }
                self.ncap += 1;
                let idx = self.ncap;
                let n = self.disjunction()?;
                if !self.eat(b')') {
                    return Err(());
                }
                Ok(Node::Group(Box::new(n), idx))
            }
            0x5B => self.class(),
            0x2E => {
                self.p += 1;
                Ok(Node::Any)
            }
            0x5C => self.escape(),
            0x2A | 0x2B | 0x3F => Err(()),
            0x7B
                if self.braces(self.p).is_some() => {
                    Err(())
                }
            _ => {
                self.p += 1;
                Ok(Node::Char(c))
            }
        }
    }

    fn hex(&self, off: usize, n: usize) -> Option<u16> {
        let mut v: u32 = 0;
        for i in 0..n {
            let c = self.at(off + i)?;
            let d = char::from_u32(c as u32)?.to_digit(16)?;
            v = v * 16 + d;
        }
        Some(v as u16)
    }

    /// After `\`: shared escapes. Returns Atom for class escapes, char otherwise.
    fn esc_common(&mut self, in_class: bool) -> P<Atom> {
        // self.p points at the char after the backslash
        let c = self.peek().ok_or(())?;
        let ch = char::from_u32(c as u32).unwrap_or('\u{FFFD}');
        self.p += 1;
        Ok(match ch {
            'd' => Atom::Esc(Item::Digit(false)),
            'D' => Atom::Esc(Item::Digit(true)),
            'w' => Atom::Esc(Item::Word(false)),
            'W' => Atom::Esc(Item::Word(true)),
            's' => Atom::Esc(Item::Space(false)),
            'S' => Atom::Esc(Item::Space(true)),
            'n' => Atom::Ch(10),
            'r' => Atom::Ch(13),
            't' => Atom::Ch(9),
            'v' => Atom::Ch(11),
            'f' => Atom::Ch(12),
            'c' => match self.peek() {
                Some(l) if (l < 128 && (l as u8).is_ascii_alphabetic()) || (in_class && (is_digit(l) || l == b'_' as u16)) => {
                    self.p += 1;
                    Atom::Ch(l % 32)
                }
                _ => {
                    self.p -= 1; // `\` stays literal, `c` re-read
                    Atom::Ch(0x5C)
                }
            },
            'x' => match self.hex(0, 2) {
                Some(v) => {
                    self.p += 2;
                    Atom::Ch(v)
                }
                None => Atom::Ch(c),
            },
            'u' => match self.hex(0, 4) {
                Some(v) => {
                    self.p += 4;
                    Atom::Ch(v)
                }
                None => Atom::Ch(c),
            },
            '0'..='7' => {
                // legacy octal (\0 is NUL)
                let mut v = (c - 48) as u32;
                let mut n = 1;
                while n < 3 {
                    match self.peek() {
                        Some(d) if (48..=55).contains(&d) && v * 8 + (d - 48) as u32 <= 0o377 => {
                            v = v * 8 + (d - 48) as u32;
                            self.p += 1;
                            n += 1;
                        }
                        _ => break,
                    }
                }
                Atom::Ch(v as u16)
            }
            _ => Atom::Ch(c),
        })
    }

    fn escape(&mut self) -> P<Node> {
        self.p += 1; // backslash
        let c = self.peek().ok_or(())?;
        if (b'1' as u16..=b'9' as u16).contains(&c) {
            // decimal escape: backreference when it names an existing group
            let mut i = self.p;
            let mut v: usize = 0;
            while let Some(&d) = self.s.get(i) {
                if !is_digit(d) {
                    break;
                }
                v = v.saturating_mul(10).saturating_add((d - 48) as usize);
                i += 1;
            }
            if v <= self.total {
                self.p = i;
                return Ok(Node::Backref(v));
            }
            if c >= b'8' as u16 {
                self.p += 1;
                return Ok(Node::Char(c));
            }
        }
        Ok(match self.esc_common(false)? {
            Atom::Ch(c) => Node::Char(c),
            Atom::Esc(it) => Node::Class(Class { neg: false, items: vec![it] }),
        })
    }

    fn class_atom(&mut self) -> P<Atom> {
        let c = self.peek().ok_or(())?;
        self.p += 1;
        if c != 0x5C {
            return Ok(Atom::Ch(c));
        }
        if self.peek() == Some(b'b' as u16) {
            self.p += 1;
            return Ok(Atom::Ch(8));
        }
        self.esc_common(true)
    }

    fn class(&mut self) -> P<Node> {
        self.p += 1; // [
        let neg = self.eat(b'^');
        let mut items = vec![];
        let push = |items: &mut Vec<Item>, a: Atom| match a {
            Atom::Ch(c) => items.push(Item::Range(c, c)),
            Atom::Esc(i) => items.push(i),
        };
        loop {
            let c = self.peek().ok_or(())?;
            if c == b']' as u16 {
                self.p += 1;
                break;
            }
            let a = self.class_atom()?;
            if self.peek() == Some(b'-' as u16) && self.at(1).is_some() && self.at(1) != Some(b']' as u16) {
                self.p += 1;
                let b = self.class_atom()?;
                match (a, b) {
                    (Atom::Ch(x), Atom::Ch(y)) => {
                        if x > y {
                            return Err(());
                        }
                        items.push(Item::Range(x, y));
                    }
                    (a, b) => {
                        push(&mut items, a);
                        items.push(Item::Range(b'-' as u16, b'-' as u16));
                        push(&mut items, b);
                    }
                }
            } else {
                push(&mut items, a);
            }
        }
        Ok(Node::Class(Class { neg, items }))
    }
}

impl Regex {
    pub fn new(src: &str, icase: bool) -> Result<Regex, ()> {
        Self::new16(&u16s(src), icase)
    }

    pub fn new16(src: &[u16], icase: bool) -> Result<Regex, ()> {
        let mut p = Parser { s: src, p: 0, ncap: 0, total: count_groups(src) };
        let root = p.disjunction()?;
        if p.p != src.len() {
            return Err(()); // stray `)`
        }
        Ok(Regex { root, ncap: p.ncap, icase })
    }

    pub fn test(&self, text: &[u16]) -> bool {
        self.exec(text, 0).is_some()
    }

    /// Search from `from` (JS lastIndex semantics, non-sticky). Group 0 is the match.
    pub fn exec(&self, text: &[u16], from: usize) -> Option<Caps> {
        let m = Matcher { text, icase: self.icase };
        let mut caps: Caps = vec![None; self.ncap + 1];
        let first = match &self.root {
            Node::Char(c) if !self.icase => Some(*c),
            Node::Seq(v) => match v.first() {
                Some(Node::Char(c)) if !self.icase => Some(*c),
                _ => None,
            },
            _ => None,
        };
        let mut start = from;
        while start <= text.len() {
            if let Some(f) = first {
                {
                    let off = text[start..].iter().position(|&c| c == f)?;
                    start += off
                }
            }
            let mut end = 0;
            if m.m(&self.root, start, false, &mut caps, &mut |j, _| {
                end = j;
                true
            }) {
                caps[0] = Some((start, end));
                return Some(caps);
            }
            start += 1;
        }
        None
    }

    /// Every match, JS `/g` iteration (empty match advances one unit).
    pub fn match_all(&self, text: &[u16]) -> Vec<Caps> {
        let mut out = vec![];
        let mut last = 0;
        while last <= text.len() {
            let Some(c) = self.exec(text, last) else { break };
            let (s, e) = c[0].unwrap_or((0, 0));
            last = if e == s { e + 1 } else { e };
            out.push(c);
        }
        out
    }

    /// `String.prototype.replace` with a `/g` regex and a replacer function.
    pub fn replace_all(&self, text: &[u16], mut f: impl FnMut(&Caps) -> Vec<u16>) -> Vec<u16> {
        let mut out = Vec::with_capacity(text.len());
        let mut pos = 0;
        for c in self.match_all(text) {
            let (s, e) = c[0].unwrap_or((0, 0));
            out.extend_from_slice(&text[pos..s]);
            out.extend(f(&c));
            pos = e;
        }
        out.extend_from_slice(&text[pos..]);
        out
    }
}

pub fn cap<'a>(text: &'a [u16], c: &Caps, n: usize) -> Option<&'a [u16]> {
    c.get(n).copied().flatten().map(|(s, e)| &text[s..e])
}

// ── matcher ──────────────────────────────────────────────────────────────────

struct Matcher<'a> {
    text: &'a [u16],
    icase: bool,
}

type K<'k> = &'k mut dyn FnMut(usize, &mut Caps) -> bool;

impl Matcher<'_> {
    fn eq(&self, a: u16, b: u16) -> bool {
        a == b || (self.icase && canon(a) == canon(b))
    }

    fn class_match(&self, cl: &Class, c: u16) -> bool {
        let mut found = cl.items.iter().any(|it| item_matches(it, c));
        if !found && self.icase {
            let cc = canon(c);
            let mut cands = vec![cc];
            if let Some(ch) = char::from_u32(cc as u32) {
                let mut l = ch.to_lowercase();
                if let (Some(x), None) = (l.next(), l.next())
                    && (x as u32) < 0x10000 {
                        cands.push(x as u16);
                    }
            }
            if let Some(ch) = char::from_u32(c as u32) {
                let mut l = ch.to_lowercase();
                if let (Some(x), None) = (l.next(), l.next())
                    && (x as u32) < 0x10000 {
                        cands.push(x as u16);
                    }
            }
            found = cands.iter().any(|&v| v != c && canon(v) == cc && cl.items.iter().any(|it| item_matches(it, v)));
        }
        found != cl.neg
    }

    fn single(&self, n: &Node, i: usize, back: bool) -> bool {
        let c = if back {
            if i == 0 {
                return false;
            }
            self.text[i - 1]
        } else {
            match self.text.get(i) {
                Some(&c) => c,
                None => return false,
            }
        };
        match n {
            Node::Char(ch) => self.eq(c, *ch),
            Node::Any => !matches!(c, 10 | 13 | 0x2028 | 0x2029),
            Node::Class(cl) => self.class_match(cl, c),
            _ => false,
        }
    }

    fn m(&self, n: &Node, i: usize, back: bool, caps: &mut Caps, k: K) -> bool {
        match n {
            Node::Empty => k(i, caps),
            Node::Char(_) | Node::Any | Node::Class(_) => {
                if self.single(n, i, back) {
                    k(if back { i - 1 } else { i + 1 }, caps)
                } else {
                    false
                }
            }
            Node::Seq(v) => self.seq(v, 0, i, back, caps, k),
            Node::Alt(v) => {
                for a in v {
                    if self.m(a, i, back, caps, k) {
                        return true;
                    }
                }
                false
            }
            Node::Group(inner, idx) => {
                let start = i;
                self.m(inner, i, back, caps, &mut |j, c| {
                    let old = c[*idx];
                    c[*idx] = Some(if back { (j, start) } else { (start, j) });
                    if k(j, c) {
                        true
                    } else {
                        c[*idx] = old;
                        false
                    }
                })
            }
            Node::Rep { node, min, max, greedy, lo, hi } => {
                if matches!(**node, Node::Char(_) | Node::Any | Node::Class(_)) {
                    self.rep_single(node, *min, *max, *greedy, i, back, caps, k)
                } else {
                    self.rep(node, *min, *max, *greedy, (*lo, *hi), i, back, caps, k)
                }
            }
            Node::Bol => i == 0 && k(i, caps),
            Node::Eol => i == self.text.len() && k(i, caps),
            Node::WordB(neg) => {
                let a = i > 0 && is_word(self.text[i - 1]);
                let b = i < self.text.len() && is_word(self.text[i]);
                ((a != b) != *neg) && k(i, caps)
            }
            Node::Look { node, ahead, neg } => {
                let saved = caps.clone();
                let ok = self.m(node, i, !*ahead, caps, &mut |_, _| true);
                if *neg {
                    *caps = saved;
                    if ok { false } else { k(i, caps) }
                } else if ok {
                    if k(i, caps) {
                        true
                    } else {
                        *caps = saved;
                        false
                    }
                } else {
                    *caps = saved;
                    false
                }
            }
            Node::Backref(n) => {
                let Some(Some((s, e))) = caps.get(*n).copied() else { return k(i, caps) };
                let len = e - s;
                let (from, to) = if back {
                    if i < len {
                        return false;
                    }
                    (i - len, i)
                } else {
                    if i + len > self.text.len() {
                        return false;
                    }
                    (i, i + len)
                };
                let same = (0..len).all(|x| self.eq(self.text[s + x], self.text[from + x]));
                same && k(if back { from } else { to }, caps)
            }
        }
    }

    fn seq(&self, v: &[Node], idx: usize, i: usize, back: bool, caps: &mut Caps, k: K) -> bool {
        if idx == v.len() {
            return k(i, caps);
        }
        let node = if back { &v[v.len() - 1 - idx] } else { &v[idx] };
        self.m(node, i, back, caps, &mut |j, c| self.seq(v, idx + 1, j, back, c, k))
    }

    #[allow(clippy::too_many_arguments)]
    fn rep_single(&self, node: &Node, min: u32, max: u32, greedy: bool, i: usize, back: bool, caps: &mut Caps, k: K) -> bool {
        let at = |c: usize| if back { i - c } else { i + c };
        let step = |c: usize| self.single(node, at(c), back);
        if greedy {
            let mut n = 0usize;
            while (n as u64) < max as u64 && step(n) {
                n += 1;
            }
            if (n as u64) < min as u64 {
                return false;
            }
            let mut c = n;
            loop {
                if k(at(c), caps) {
                    return true;
                }
                if c == min as usize {
                    return false;
                }
                c -= 1;
            }
        } else {
            let mut c = 0usize;
            while (c as u64) < min as u64 {
                if !step(c) {
                    return false;
                }
                c += 1;
            }
            loop {
                if k(at(c), caps) {
                    return true;
                }
                if (c as u64) >= max as u64 || !step(c) {
                    return false;
                }
                c += 1;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rep(&self, node: &Node, min: u32, max: u32, greedy: bool, groups: (usize, usize), i: usize, back: bool, caps: &mut Caps, k: K) -> bool {
        if max == 0 {
            return k(i, caps);
        }
        let (lo, hi) = groups;
        let hi = hi.min(caps.len());
        let lo = lo.min(hi);
        let try_body = |caps: &mut Caps, k: K| -> bool {
            let saved: Vec<_> = caps[lo..hi].to_vec();
            for c in caps[lo..hi].iter_mut() {
                *c = None;
            }
            let r = self.m(node, i, back, caps, &mut |j, c| {
                if min == 0 && j == i {
                    return false;
                }
                let nmax = if max == INF { INF } else { max - 1 };
                self.rep(node, min.saturating_sub(1), nmax, greedy, groups, j, back, c, k)
            });
            if !r {
                caps[lo..hi].copy_from_slice(&saved);
            }
            r
        };
        if min > 0 {
            return try_body(caps, k);
        }
        if greedy {
            if try_body(caps, k) {
                return true;
            }
            k(i, caps)
        } else {
            if k(i, caps) {
                return true;
            }
            try_body(caps, k)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(p: &str, t: &str) -> Option<String> {
        let r = Regex::new(p, false).ok()?;
        let u = u16s(t);
        r.exec(&u, 0).map(|c| string_of(cap(&u, &c, 0).unwrap_or(&[])))
    }

    #[test]
    fn basics() {
        assert_eq!(find("a+b", "xaaab").as_deref(), Some("aaab"));
        assert_eq!(find("a+?", "aaa").as_deref(), Some("a"));
        assert_eq!(find(r"\bgh\s+pr\b", "x gh  pr y").as_deref(), Some("gh  pr"));
        assert_eq!(find(r"(?<![A-Za-z])ab", "xab ab").as_deref(), Some("ab"));
        assert_eq!(find(r"^(['\x22])(.*)\1$", "'hi'").as_deref(), Some("'hi'"));
        assert_eq!(find(r"a{2,3}", "aaaa").as_deref(), Some("aaa"));
        assert_eq!(find(r"x{", "x{").as_deref(), Some("x{"));
        assert!(Regex::new("(?i)a", false).is_err());
        assert!(Regex::new("a**", false).is_err());
    }

    #[test]
    fn js_numbers() {
        assert_eq!(num_to_js(3.0), "3");
        assert_eq!(num_to_js(0.1), "0.1");
        assert_eq!(num_to_js(1e21), "1e+21");
        assert_eq!(num_to_js(1.5e-7), "1.5e-7");
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(4.5, 0), "5");
        assert_eq!(to_fixed(21.0, 2), "21.00");
    }
}
