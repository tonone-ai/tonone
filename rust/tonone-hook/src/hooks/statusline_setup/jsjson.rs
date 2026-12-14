//! JS-faithful JSON for the session hooks that rewrite user files.
//! `JSON.parse` + `JSON.stringify` semantics: own-key order (array-index keys
//! first, ascending; duplicate keys keep their first position, last value),
//! JS number formatting, and JS truthiness / String() coercion.
//! Shared by statusline_setup, star_ask, onboard and notify via
//! `super::statusline_setup::jsjson` (copied patterns, not a public API).
//! Known limit: lone UTF-16 surrogates become U+FFFD.

use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    /// Own property of an object; None for anything else (JS: `undefined`).
    pub fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

pub fn truthy(v: &J) -> bool {
    match v {
        J::Null => false,
        J::Bool(b) => *b,
        J::Num(n) => *n != 0.0 && !n.is_nan(),
        J::Str(s) => !s.is_empty(),
        J::Arr(_) | J::Obj(_) => true,
    }
}

pub fn truthy_value(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// JS `String(v)`.
pub fn js_string(v: &J) -> String {
    match v {
        J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) => num_to_string(*n),
        J::Str(s) => s.clone(),
        J::Arr(a) => a
            .iter()
            .map(|e| if *e == J::Null { String::new() } else { js_string(e) })
            .collect::<Vec<_>>()
            .join(","),
        J::Obj(_) => "[object Object]".into(),
    }
}

/// serde Value -> J. Object key order is serde's (sorted) then JS-normalised:
/// the original order is not recoverable from a parsed `Value`.
pub fn from_value(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Number(n) => J::Num(n.as_f64().unwrap_or(0.0)),
        Value::String(s) => J::Str(s.clone()),
        Value::Array(a) => J::Arr(a.iter().map(from_value).collect()),
        Value::Object(m) => {
            let mut e: Vec<(String, J)> = m.iter().map(|(k, v)| (k.clone(), from_value(v))).collect();
            order_keys(&mut e);
            J::Obj(e)
        }
    }
}

fn is_array_index(k: &str) -> bool {
    let b = k.as_bytes();
    !b.is_empty()
        && b.len() <= 10
        && b.iter().all(u8::is_ascii_digit)
        && (b.len() == 1 || b[0] != b'0')
        && k.parse::<u64>().is_ok_and(|n| n <= 4_294_967_294)
}

fn order_keys(e: &mut Vec<(String, J)>) {
    if !e.iter().any(|(k, _)| is_array_index(k)) {
        return;
    }
    let (mut idx, rest): (Vec<_>, Vec<_>) = std::mem::take(e).into_iter().partition(|(k, _)| is_array_index(k));
    idx.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
    idx.extend(rest);
    *e = idx;
}

/// Set an own property the way `obj[key] = v` does: replace in place, else append
/// (array-index keys would sort first; `statusLine` never is one).
pub fn set(entries: &mut Vec<(String, J)>, key: &str, v: J) {
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = v,
        None => entries.push((key.to_string(), v)),
    }
}

// ── parse ─────────────────────────────────────────────────────────────────────

struct P<'a> {
    b: &'a [u8],
    s: &'a str,
    i: usize,
}

pub fn parse(s: &str) -> Option<J> {
    let mut p = P { b: s.as_bytes(), s, i: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    (p.i == p.b.len()).then_some(v)
}

impl P<'_> {
    fn ws(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn lit(&mut self, w: &str, v: J) -> Option<J> {
        if self.b[self.i..].starts_with(w.as_bytes()) {
            self.i += w.len();
            Some(v)
        } else {
            None
        }
    }

    fn value(&mut self) -> Option<J> {
        match *self.b.get(self.i)? {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => self.string().map(J::Str),
            b't' => self.lit("true", J::Bool(true)),
            b'f' => self.lit("false", J::Bool(false)),
            b'n' => self.lit("null", J::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn number(&mut self) -> Option<J> {
        let st = self.i;
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i)? {
            b'0' => self.i += 1,
            b'1'..=b'9' => self.digits(),
            _ => return None,
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !self.b.get(self.i)?.is_ascii_digit() {
                return None;
            }
            self.digits();
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !self.b.get(self.i)?.is_ascii_digit() {
                return None;
            }
            self.digits();
        }
        self.s[st..self.i].parse::<f64>().ok().map(J::Num)
    }

    fn digits(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let h = self.s.get(self.i..self.i + 4)?;
        if !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.i += 1; // opening quote
        let mut out = String::new();
        loop {
            let st = self.i;
            while let Some(&c) = self.b.get(self.i) {
                if c == b'"' || c == b'\\' || c < 0x20 {
                    break;
                }
                self.i += 1;
            }
            out.push_str(&self.s[st..self.i]);
            match *self.b.get(self.i)? {
                b'"' => {
                    self.i += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.i += 1;
                    let c = *self.b.get(self.i)?;
                    self.i += 1;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let ch = if (0xD800..0xDC00).contains(&hi) && self.b[self.i..].starts_with(b"\\u") {
                                let save = self.i;
                                self.i += 2;
                                match self.hex4() {
                                    Some(lo) if (0xDC00..0xE000).contains(&lo) => {
                                        char::from_u32(0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00))
                                    }
                                    _ => {
                                        self.i = save;
                                        None
                                    }
                                }
                            } else {
                                char::from_u32(hi)
                            };
                            out.push(ch.unwrap_or('\u{fffd}'));
                        }
                        _ => return None,
                    }
                }
                _ => return None, // raw control character
            }
        }
    }

    fn array(&mut self) -> Option<J> {
        self.i += 1;
        let mut v = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Some(J::Arr(v));
        }
        loop {
            self.ws();
            v.push(self.value()?);
            self.ws();
            match *self.b.get(self.i)? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    return Some(J::Arr(v));
                }
                _ => return None,
            }
        }
    }

    fn object(&mut self) -> Option<J> {
        self.i += 1;
        let mut e: Vec<(String, J)> = Vec::new();
        let mut pos: HashMap<String, usize> = HashMap::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Some(J::Obj(e));
        }
        loop {
            self.ws();
            if self.b.get(self.i) != Some(&b'"') {
                return None;
            }
            let k = self.string()?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return None;
            }
            self.i += 1;
            self.ws();
            let v = self.value()?;
            match pos.get(&k) {
                Some(&at) => e[at].1 = v,
                None => {
                    pos.insert(k.clone(), e.len());
                    e.push((k, v));
                }
            }
            self.ws();
            match *self.b.get(self.i)? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    order_keys(&mut e);
                    return Some(J::Obj(e));
                }
                _ => return None,
            }
        }
    }
}

// ── stringify ─────────────────────────────────────────────────────────────────

/// `JSON.stringify(string)`.
pub fn quote(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\u{8}' => o.push_str("\\b"),
            '\u{c}' => o.push_str("\\f"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// JS `Number::toString` for finite values; `JSON.stringify` maps non-finite to null upstream.
pub fn num_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity" } else { "Infinity" }.into();
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let e = format!("{:e}", x.abs());
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exp.parse::<i32>().unwrap_or(0) + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let ex = n - 1;
        let s = if ex < 0 { '-' } else { '+' };
        if k == 1 {
            format!("{digits}e{s}{}", ex.abs())
        } else {
            format!("{}.{}e{s}{}", &digits[..1], &digits[1..], ex.abs())
        }
    };
    format!("{sign}{body}")
}

/// `JSON.stringify(v)` or `JSON.stringify(v, null, 2)`.
pub fn stringify(v: &J, pretty: bool) -> String {
    let mut o = String::new();
    write(v, pretty, 0, &mut o);
    o
}

fn nl(pretty: bool, depth: usize, o: &mut String) {
    if pretty {
        o.push('\n');
        for _ in 0..depth {
            o.push_str("  ");
        }
    }
}

fn write(v: &J, pretty: bool, depth: usize, o: &mut String) {
    match v {
        J::Null => o.push_str("null"),
        J::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => o.push_str(&if n.is_finite() { num_to_string(*n) } else { "null".into() }),
        J::Str(s) => o.push_str(&quote(s)),
        J::Arr(a) if a.is_empty() => o.push_str("[]"),
        J::Arr(a) => {
            o.push('[');
            for (i, e) in a.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                nl(pretty, depth + 1, o);
                write(e, pretty, depth + 1, o);
            }
            nl(pretty, depth, o);
            o.push(']');
        }
        J::Obj(m) if m.is_empty() => o.push_str("{}"),
        J::Obj(m) => {
            o.push('{');
            for (i, (k, e)) in m.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                nl(pretty, depth + 1, o);
                o.push_str(&quote(k));
                o.push(':');
                if pretty {
                    o.push(' ');
                }
                write(e, pretty, depth + 1, o);
            }
            nl(pretty, depth, o);
            o.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (n, s) in [
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (1.5e-7, "1.5e-7"),
            (0.000001, "0.000001"),
            (123.456, "123.456"),
            (-0.0, "0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (9007199254740993.0, "9007199254740992"),
        ] {
            assert_eq!(num_to_string(n), s);
        }
    }

    #[test]
    fn order_and_dups() {
        let v = parse(r#"{"b":1,"2":2,"a":3,"1":4,"b":5}"#).unwrap();
        assert_eq!(stringify(&v, false), r#"{"1":4,"2":2,"b":5,"a":3}"#);
        assert_eq!(stringify(&parse("[1,{\"a\":[]}]").unwrap(), true), "[\n  1,\n  {\n    \"a\": []\n  }\n]");
    }

    #[test]
    fn rejects() {
        for s in ["", "{", "[1,]", "{\"a\":1,}", "01", "1.", "\u{feff}1", "'a'", "{\"a\":\"\n\"}", "nul", "[] x"] {
            assert!(parse(s).is_none(), "{s:?}");
        }
    }
}
