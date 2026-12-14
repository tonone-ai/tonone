//! Port of hooks/tonone-agent-tracker.js (PostToolUse, Agent).
//! Keeps `<tmpdir>/tonone-agents-<session>.json` (read by the statusline): start/finish of subagents,
//! entries older than 10 minutes pruned. No stdout, always exit 0 (JS swallows every failure).
//!
//! The state file is re-serialised like JSON.stringify, so it is modelled as JS values with
//! insertion-ordered objects and UTF-16 strings (`J`). Every spot where the JS throws a TypeError
//! (and so writes nothing) returns early here.
//!
//! shortcut: nested objects arriving via stdin (agentId/model/description as objects) lose key
//! insertion order (serde_json Map is sorted) and lone-surrogate escapes become U+FFFD. Upgrade by
//! enabling serde_json `preserve_order` + a raw stdin hook if real payloads ever carry them.

use super::elephant_recall::{js_num, js_string, js_trim, now_ms};
use serde_json::Value;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

#[derive(Clone, Debug)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(Vec<u16>),
    Arr(Vec<J>),
    Obj(Vec<(Vec<u16>, J)>),
}

fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn is_index_key(k: &[u16]) -> Option<u32> {
    if k.is_empty() || k.len() > 10 || (k[0] == b'0' as u16 && k.len() > 1) {
        return None;
    }
    let mut n: u64 = 0;
    for &c in k {
        if !(b'0' as u16..=b'9' as u16).contains(&c) {
            return None;
        }
        n = n * 10 + u64::from(c - b'0' as u16);
    }
    (n <= 4_294_967_294).then_some(n as u32)
}

/// JS property enumeration order: integer-like keys ascending, then the rest in insertion order.
fn normalize(mut props: Vec<(Vec<u16>, J)>) -> Vec<(Vec<u16>, J)> {
    if props.iter().any(|(k, _)| is_index_key(k).is_some()) {
        let (mut idx, rest): (Vec<_>, Vec<_>) = props.into_iter().partition(|(k, _)| is_index_key(k).is_some());
        idx.sort_by_key(|(k, _)| is_index_key(k));
        idx.extend(rest);
        props = idx;
    }
    props
}

fn set(props: &mut Vec<(Vec<u16>, J)>, key: &str, v: J) {
    let k = u16s(key);
    match props.iter_mut().find(|(pk, _)| *pk == k) {
        Some(slot) => slot.1 = v,
        None => props.push((k, v)),
    }
}

fn get<'a>(props: &'a [(Vec<u16>, J)], key: &str) -> Option<&'a J> {
    let k = u16s(key);
    props.iter().find(|(pk, _)| *pk == k).map(|(_, v)| v)
}

fn from_value(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Number(n) => J::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => J::Str(u16s(s)),
        Value::Array(a) => J::Arr(a.iter().map(from_value).collect()),
        Value::Object(m) => J::Obj(normalize(m.iter().map(|(k, v)| (u16s(k), from_value(v))).collect())),
    }
}

// ---------------------------------------------------------------- JSON.parse

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn lit(&mut self, s: &str, v: J) -> Option<J> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Some(v)
        } else {
            None
        }
    }

    fn hex4(&mut self) -> Option<u16> {
        let h = self.b.get(self.i..self.i + 4)?;
        let mut n = 0u16;
        for &c in h {
            n = n * 16 + (c as char).to_digit(16)? as u16;
        }
        self.i += 4;
        Some(n)
    }

    fn string(&mut self) -> Option<Vec<u16>> {
        self.i += 1; // opening quote
        let mut out: Vec<u16> = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    out.push(match e {
                        b'"' => 0x22,
                        b'\\' => 0x5c,
                        b'/' => 0x2f,
                        b'b' => 8,
                        b'f' => 12,
                        b'n' => 10,
                        b'r' => 13,
                        b't' => 9,
                        b'u' => self.hex4()?,
                        _ => return None,
                    });
                }
                0..=0x1f => return None,
                _ => {
                    // copy one UTF-8 char (input came from a lossy-decoded String, so it is valid)
                    let len = match c {
                        0..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    let s = std::str::from_utf8(self.b.get(self.i..self.i + len)?).ok()?;
                    out.extend(s.encode_utf16());
                    self.i += len;
                }
            }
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
        std::str::from_utf8(&self.b[st..self.i]).ok()?.parse::<f64>().ok().map(J::Num)
    }

    fn digits(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Option<J> {
        self.ws();
        match *self.b.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut props: Vec<(Vec<u16>, J)> = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Some(J::Obj(props));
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
                    let v = self.value()?;
                    match props.iter_mut().find(|(pk, _)| *pk == k) {
                        Some(slot) => slot.1 = v,
                        None => props.push((k, v)),
                    }
                    self.ws();
                    match self.b.get(self.i)? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Some(J::Obj(normalize(props)));
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Some(J::Arr(items));
                }
                loop {
                    items.push(self.value()?);
                    self.ws();
                    match self.b.get(self.i)? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Some(J::Arr(items));
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => self.string().map(J::Str),
            b't' => self.lit("true", J::Bool(true)),
            b'f' => self.lit("false", J::Bool(false)),
            b'n' => self.lit("null", J::Null),
            _ => self.number(),
        }
    }
}

fn parse(text: &str) -> Option<J> {
    let mut p = P { b: text.as_bytes(), i: 0 };
    let v = p.value()?;
    p.ws();
    (p.i == p.b.len()).then_some(v)
}

// ------------------------------------------------------------ JSON.stringify

fn write_str(out: &mut String, s: &[u16]) {
    out.push('"');
    for r in char::decode_utf16(s.iter().copied()) {
        match r {
            Ok('"') => out.push_str("\\\""),
            Ok('\\') => out.push_str("\\\\"),
            Ok('\u{8}') => out.push_str("\\b"),
            Ok('\u{c}') => out.push_str("\\f"),
            Ok('\n') => out.push_str("\\n"),
            Ok('\r') => out.push_str("\\r"),
            Ok('\t') => out.push_str("\\t"),
            Ok(c) if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            Ok(c) => out.push(c),
            Err(e) => out.push_str(&format!("\\u{:04x}", e.unpaired_surrogate())),
        }
    }
    out.push('"');
}

fn stringify(v: &J, out: &mut String) {
    match v {
        J::Null => out.push_str("null"),
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => out.push_str(&if n.is_finite() { js_num(*n) } else { "null".into() }),
        J::Str(s) => write_str(out, s),
        J::Arr(a) => {
            out.push('[');
            for (i, e) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                stringify(e, out);
            }
            out.push(']');
        }
        J::Obj(p) => {
            out.push('{');
            for (i, (k, e)) in p.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_str(out, k);
                out.push(':');
                stringify(e, out);
            }
            out.push('}');
        }
    }
}

// ------------------------------------------------------------- JS semantics

fn truthy(v: &J) -> bool {
    match v {
        J::Null => false,
        J::Bool(b) => *b,
        J::Num(n) => *n != 0.0 && !n.is_nan(),
        J::Str(s) => !s.is_empty(),
        J::Arr(_) | J::Obj(_) => true,
    }
}

fn str_to_num(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    for (p, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(d) = t.strip_prefix(p) {
            return if d.is_empty() { f64::NAN } else { d.chars().try_fold(0f64, |a, c| c.to_digit(radix).map(|x| a * f64::from(radix) + f64::from(x))).unwrap_or(f64::NAN) };
        }
    }
    if !t.chars().all(|c| "0123456789.eE+-".contains(c)) {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

fn j_to_string(v: &J) -> String {
    match v {
        J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) => js_num(*n),
        J::Str(s) => String::from_utf16_lossy(s),
        J::Arr(a) => a.iter().map(|e| if matches!(e, J::Null) { String::new() } else { j_to_string(e) }).collect::<Vec<_>>().join(","),
        J::Obj(_) => "[object Object]".into(),
    }
}

/// ToNumber(ToPrimitive(v)) for the right side of `a.started > cutoff`.
fn to_number(v: &J) -> f64 {
    match v {
        J::Null => 0.0,
        J::Bool(b) => f64::from(u8::from(*b)),
        J::Num(n) => *n,
        J::Str(s) => str_to_num(&String::from_utf16_lossy(s)),
        J::Arr(_) => str_to_num(&j_to_string(v)),
        J::Obj(_) => f64::NAN,
    }
}

fn strict_eq(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Null, J::Null) => true,
        (J::Bool(x), J::Bool(y)) => x == y,
        (J::Num(x), J::Num(y)) => x == y,
        (J::Str(x), J::Str(y)) => x == y,
        _ => false,
    }
}

// ------------------------------------------------------------------- paths

/// os.tmpdir() + path.join(tmpdir, file), POSIX normalisation.
fn bridge_path(file: &str) -> PathBuf {
    let mut dir = Vec::new();
    for k in ["TMPDIR", "TMP", "TEMP"] {
        if let Some(v) = std::env::var_os(k).filter(|v| !v.is_empty()) {
            dir = v.into_vec();
            break;
        }
    }
    if dir.is_empty() {
        dir = b"/tmp".to_vec();
    }
    if dir.len() > 1 && dir.ends_with(b"/") {
        dir.pop();
    }
    let abs = dir.first() == Some(&b'/');
    let mut full = dir;
    full.push(b'/');
    full.extend_from_slice(file.as_bytes());
    let mut stack: Vec<&[u8]> = Vec::new();
    for seg in full.split(|&c| c == b'/') {
        match seg {
            b"" | b"." => {}
            b".." => {
                if stack.last().is_some_and(|l| *l != b"..") {
                    stack.pop();
                } else if !abs {
                    stack.push(seg);
                }
            }
            _ => stack.push(seg),
        }
    }
    let mut out = if abs { b"/".to_vec() } else { Vec::new() };
    out.extend(stack.join(&b'/'));
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

// --------------------------------------------------------------------- hook

fn desc_of(ti: Option<&Value>) -> Option<J> {
    let prop = |k: &str| ti.and_then(|t| t.get(k));
    if let Some(d) = prop("description").map(from_value).filter(truthy) {
        return Some(d);
    }
    match prop("prompt") {
        None | Some(Value::Null) => Some(J::Str(u16s("agent"))),
        Some(Value::String(s)) => {
            let mut u = u16s(s);
            u.truncate(40);
            Some(if u.is_empty() { J::Str(u16s("agent")) } else { J::Str(u) })
        }
        Some(Value::Array(a)) => Some(J::Arr(a.iter().take(40).map(from_value).collect())),
        Some(_) => None, // `.slice` is not a function -> TypeError -> nothing written
    }
}

fn run_inner(event: &Value) -> Option<()> {
    let session = event.get("session_id").filter(|v| super::elephant_recall::js_truthy(v))?;
    let session = js_string(session);
    if session.contains('/') || session.contains('\\') || session.contains("..") {
        return None;
    }
    let bridge = bridge_path(&format!("tonone-agents-{session}.json"));

    let mut state = fs::read(&bridge)
        .ok()
        .and_then(|b| parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_else(|| J::Obj(vec![(u16s("agents"), J::Arr(vec![]))]));

    let ti = event.get("tool_input").filter(|v| v.is_object());
    let to = event.get("tool_output").filter(|v| v.is_object());
    let desc = desc_of(ti)?;
    let agent_id = to.and_then(|t| t.get("agentId")).map(from_value).unwrap_or(J::Null);
    let output_truthy = to.and_then(|t| t.get("output")).is_some_and(|v| truthy(&from_value(v)));
    let is_start = truthy(&agent_id) && !output_truthy;

    let J::Obj(props) = &mut state else { return None };
    let agents: Vec<J> = if is_start {
        let model = ti.and_then(|t| t.get("model")).map(from_value).filter(truthy).unwrap_or(J::Null);
        let mut list = match get(props, "agents")? {
            J::Arr(a) => a.clone(),
            J::Str(_) => vec![], // spread of a string yields strings; the prune drops them all
            _ => return None,
        };
        list.push(J::Obj(vec![
            (u16s("id"), agent_id),
            (u16s("desc"), desc),
            (u16s("model"), model),
            (u16s("started"), J::Num(now_ms() as f64)),
            (u16s("finished"), J::Null),
        ]));
        list
    } else {
        let J::Arr(list) = get(props, "agents")? else { return None };
        let now = now_ms() as f64;
        let mut out = Vec::with_capacity(list.len());
        for a in list {
            match a {
                J::Null => return None,
                J::Obj(p) => {
                    let hit = get(p, "desc").is_some_and(|d| strict_eq(d, &desc)) && !get(p, "finished").is_some_and(truthy);
                    if hit {
                        let mut np = p.clone();
                        set(&mut np, "finished", J::Num(now));
                        out.push(J::Obj(np));
                    } else {
                        out.push(a.clone());
                    }
                }
                _ => out.push(a.clone()),
            }
        }
        out
    };

    let cutoff = now_ms() as f64 - 600_000.0;
    let mut kept = Vec::new();
    for a in agents {
        match &a {
            J::Null => return None,
            J::Obj(p) if get(p, "started").is_some_and(|s| to_number(s) > cutoff) => kept.push(a),
            _ => {}
        }
    }
    set(props, "agents", J::Arr(kept));

    let mut text = String::new();
    stringify(&state, &mut text);
    let mut tmp = bridge.clone().into_os_string();
    tmp.push(format!(".tmp.{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).ok()?;
    fs::rename(&tmp, &bridge).ok()
}

pub fn run(event: &Value) {
    let _ = run_inner(event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_order_and_escapes() {
        let src = r#"{"b":1,"2":[null,true,"\ud83d","a\u0001"],"1":{"z":1.5e300}}"#;
        let mut out = String::new();
        stringify(&parse(src).unwrap(), &mut out);
        assert_eq!(out, r#"{"1":{"z":1.5e+300},"2":[null,true,"\ud83d","a\u0001"],"b":1}"#);
    }

    #[test]
    fn strict_json_only() {
        for bad in ["", "{", "[1,]", "01", "'a'", "{\"a\":1,}", "\"\t\"", "1 2", "+1", ".5"] {
            assert!(parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn numeric_strings() {
        assert_eq!(str_to_num(" 12 "), 12.0);
        assert!(str_to_num("inf").is_nan());
        assert_eq!(str_to_num("0x10"), 16.0);
        assert_eq!(str_to_num(""), 0.0);
    }

    #[test]
    fn path_join_normalises() {
        unsafe { std::env::set_var("TMPDIR", "/a//b/./c/../d/") };
        assert_eq!(bridge_path("x.json"), PathBuf::from("/a/b/d/x.json"));
    }
}
