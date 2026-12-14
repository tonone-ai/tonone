//! Port of elephant/hooks/elephant-version-guard.js (PreToolUse, Bash).
//! On `git push`: read ./.elephant-versions.json, extract a version from each
//! registered source, and deny (JSON on stdout, exit 0) when they disagree.
//!
//! Registry regexes are user-supplied JS regexes (flag `m`), so `jsre` below is a small
//! JS-compatible backtracking engine over UTF-16 units (no regex crate). Known gaps vs V8:
//! lookbehind captures, unicode-id group names, prototype-chain keys in the jq fallback.
//! JS crashes (uncaught TypeError / EISDIR) exit 1, replicated via `emit("", 1)`.

use super::elephant_autorecord::{command_value, is_word, js_num, js_space, js_string, js_trim, js_truthy};
use crate::event::emit;
use serde_json::Value;
use std::fs;
use std::process::{Command, Stdio};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_OUT_BYTES: usize = 1024 * 1024;
const MAX_PATTERN_LEN: usize = 200;
/// Regex matching runs on its own thread with this stack; the engine stops at `STACK_BYTES - 32 MiB`.
const STACK_BYTES: usize = 512 << 20;

// ------------------------------------------------------------------ git push

/// `cmd.replace(/"[^"]*"|'[^']*'/g, '""')`
fn strip_quoted(cmd: &str) -> Vec<char> {
    let c: Vec<char> = cmd.chars().collect();
    let mut out = Vec::with_capacity(c.len());
    let mut i = 0;
    while i < c.len() {
        if (c[i] == '"' || c[i] == '\'')
            && let Some(rel) = c[i + 1..].iter().position(|&x| x == c[i])
        {
            out.extend(['"', '"']);
            i += rel + 2;
            continue;
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

fn is_push_token(t: &[char]) -> bool {
    t.len() >= 4 && t[..4] == ['p', 'u', 's', 'h'] && !t.get(4).is_some_and(|c| is_word(*c))
}

/// `/(?:^|[;&|(]\s*)git(?:\s+-\S+(?:\s+[^-\s]\S*)?)*\s+push\b/`
fn matches_push(b: &[char]) -> bool {
    for g in 0..b.len() {
        if b.get(g..g + 3) != Some(&['g', 'i', 't']) {
            continue;
        }
        if g > 0 {
            let mut k = g;
            while k > 0 && js_space(b[k - 1]) {
                k -= 1;
            }
            if k == 0 || !matches!(b[k - 1], ';' | '&' | '|' | '(') {
                continue;
            }
        }
        let mut i = g + 3;
        if !b.get(i).is_some_and(|c| js_space(*c)) {
            continue;
        }
        // Lazy token walk. `cur`: tokens so far were consumed as (flag [value])*;
        // `flag_prev`: the previous token was a flag reached that way (so this one may be its value).
        let (mut cur, mut flag_prev) = (true, false);
        while i < b.len() {
            while i < b.len() && js_space(b[i]) {
                i += 1;
            }
            let st = i;
            while i < b.len() && !js_space(b[i]) {
                i += 1;
            }
            if i == st {
                break;
            }
            let t = &b[st..i];
            if cur && is_push_token(t) {
                return true;
            }
            let flag_here = cur && t.len() >= 2 && t[0] == '-';
            cur = flag_here || (flag_prev && t[0] != '-');
            flag_prev = flag_here;
            if !cur && !flag_prev {
                break;
            }
        }
    }
    false
}

/// `/\s(?:--delete|-d)\b/`
fn has_delete(b: &[char]) -> bool {
    for i in 0..b.len() {
        if !js_space(b[i]) {
            continue;
        }
        for w in ["--delete", "-d"] {
            let wc: Vec<char> = w.chars().collect();
            if b.get(i + 1..i + 1 + wc.len()) == Some(&wc[..])
                && !b.get(i + 1 + wc.len()).is_some_and(|c| is_word(*c))
            {
                return true;
            }
        }
    }
    false
}

fn is_git_push(cmd: &str) -> bool {
    let bare = strip_quoted(cmd);
    matches_push(&bare) && !has_delete(&bare)
}

// ------------------------------------------------------------- path + version

fn sanitize(v: &str) -> Option<String> {
    (!v.is_empty() && v.len() <= 64 && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-')))
        .then(|| v.to_string())
}

/// path.resolve(root, file) must stay strictly under root (lexical only, like the JS).
fn safe_path(file: Option<&Value>, root: &str) -> Option<String> {
    let f = file?.as_str()?;
    if f.is_empty() || f.starts_with('/') {
        return None;
    }
    let mut stack: Vec<&str> = Vec::new();
    let joined = format!("{root}/{f}");
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            s => stack.push(s),
        }
    }
    let resolved = format!("/{}", stack.join("/"));
    resolved.starts_with(&format!("{root}/")).then_some(resolved)
}

fn regex_match(content: &str, pattern: Option<&Value>) -> Option<String> {
    let pat: Vec<u16> = pattern?.as_str()?.encode_utf16().collect();
    if pat.len() > MAX_PATTERN_LEN {
        return None;
    }
    let text: Vec<u16> = content.encode_utf16().collect();
    // deep recursion on pathological patterns: run on a big stack; panic/overflow-safe join
    let run = move || {
        let re = jsre::Re::new(&pat)?;
        let (a, b) = re.group1(&text, STACK_BYTES - (32 << 20))?;
        Some(String::from_utf16_lossy(&text[a..b]))
    };
    let g = std::thread::Builder::new()
        .stack_size(STACK_BYTES)
        .spawn(run)
        .ok()?
        .join()
        .ok()??;
    sanitize(&g)
}

/// Minimal JS value model for the jq fallback walker.
enum V<'a> {
    J(&'a Value),
    S(String),
    Num(f64),
    Undef,
}

impl V<'_> {
    fn truthy(&self) -> bool {
        match self {
            V::J(v) => js_truthy(v),
            V::S(s) => !s.is_empty(),
            V::Num(n) => *n != 0.0,
            V::Undef => false,
        }
    }
    fn nullish(&self) -> bool {
        matches!(self, V::Undef | V::J(Value::Null))
    }
    fn to_js_string(&self) -> String {
        match self {
            V::J(v) => js_string(v),
            V::S(s) => s.clone(),
            V::Num(n) => js_num(*n),
            V::Undef => "undefined".into(),
        }
    }
}

fn unit_str(s: &str, idx: usize) -> V<'static> {
    s.encode_utf16()
        .nth(idx)
        .map_or(V::Undef, |u| V::S(String::from_utf16_lossy(&[u])))
}

fn prop_idx<'a>(v: &V<'a>, idx: usize) -> V<'a> {
    match v {
        V::J(Value::Array(a)) => a.get(idx).map_or(V::Undef, V::J),
        V::J(Value::String(s)) => unit_str(s, idx),
        V::S(s) => unit_str(s, idx),
        V::J(Value::Object(o)) => o.get(&idx.to_string()).map_or(V::Undef, V::J),
        _ => V::Undef,
    }
}

fn prop_key<'a>(v: &V<'a>, key: &str) -> V<'a> {
    let canonical_index = key
        .parse::<usize>()
        .ok()
        .filter(|n| n.to_string() == key);
    match v {
        V::J(Value::Object(o)) => o.get(key).map_or(V::Undef, V::J),
        V::J(Value::Array(a)) => match canonical_index {
            Some(n) => a.get(n).map_or(V::Undef, V::J),
            None if key == "length" => V::Num(a.len() as f64),
            None => V::Undef,
        },
        V::J(Value::String(s)) => str_prop(s, key, canonical_index),
        V::S(s) => str_prop(s, key, canonical_index),
        _ => V::Undef,
    }
}

fn str_prop(s: &str, key: &str, idx: Option<usize>) -> V<'static> {
    match idx {
        Some(n) => unit_str(s, n),
        None if key == "length" => V::Num(s.encode_utf16().count() as f64),
        None => V::Undef,
    }
}

/// `p.match(/^(.+)\[(\d+)\]$/)` -> (key, digits). `.` excludes line terminators.
fn bracket_index(p: &str) -> Option<(&str, &str)> {
    let inner = p.strip_suffix(']')?;
    let lb = inner.rfind('[')?;
    let digits = &inner[lb + 1..];
    let key = &p[..lb];
    (!digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && !key.is_empty()
        && !key.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
    .then_some((key, digits))
}

fn walk_jq(content: &str, jq: &str) -> Option<String> {
    let obj: Value = serde_json::from_str(content).ok()?;
    let path = jq.strip_prefix('.').unwrap_or(jq);
    let mut val = V::J(&obj);
    for p in path.split('.') {
        if val.nullish() {
            return None; // TypeError on null/undefined member access is caught -> null
        }
        val = match bracket_index(p) {
            Some((key, digits)) => {
                let base = prop_key(&val, key);
                match digits.parse::<usize>() {
                    Ok(n) if base.truthy() => prop_idx(&base, n),
                    _ => V::Undef,
                }
            }
            None => prop_key(&val, p),
        };
        if val.nullish() {
            return None;
        }
    }
    sanitize(&val.to_js_string())
}

/// Err(()) = the JS would crash (uncaught exception).
fn extract_version(source: &Value, root: &str) -> Result<Option<String>, ()> {
    let Some(path) = safe_path(source.get("file"), root) else { return Ok(None) };
    if !std::path::Path::new(&path).exists() {
        return Ok(None);
    }
    let md = fs::metadata(&path).map_err(|_| ())?;
    if md.len() > MAX_FILE_BYTES {
        return Ok(None);
    }
    let content = String::from_utf8_lossy(&fs::read(&path).map_err(|_| ())?).into_owned();
    match source.get("type").and_then(Value::as_str) {
        Some("json") => {
            let Some(jq) = source.get("jq").and_then(Value::as_str).filter(|j| !j.starts_with('-'))
            else {
                return Ok(None);
            };
            let out = Command::new("jq")
                .arg("-r")
                .arg(jq)
                .arg(&path)
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            if let Ok(o) = out
                && o.status.success()
                && o.stdout.len() <= MAX_OUT_BYTES
            {
                let s = String::from_utf8_lossy(&o.stdout);
                let s = js_trim(&s);
                return Ok(if s == "null" || s.is_empty() { None } else { sanitize(s) });
            }
            Ok(walk_jq(&content, jq))
        }
        Some("regex" | "toml" | "yaml") => Ok(regex_match(&content, source.get("pattern"))),
        _ => Ok(None),
    }
}

// --------------------------------------------------------------------- hook

pub fn run(event: &Value) {
    let Some(cmd_v) = command_value(event) else { return };
    let Some(cmd) = cmd_v.as_str() else {
        // JS: cmd.replace is not a function -> exit 1, only when raw stdin contains "push"
        if event.to_string().contains("push") {
            emit("", 1);
        }
        return;
    };
    if !is_git_push(cmd) {
        return;
    }
    let Ok(cwd) = std::env::current_dir() else { emit("", 1) };
    let root = cwd.to_string_lossy().into_owned();
    let reg_file = cwd.join(".elephant-versions.json");
    if !reg_file.exists() {
        return;
    }
    let Ok(bytes) = fs::read(&reg_file) else { return };
    let Ok(registry) = serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes)) else {
        return;
    };
    // registry.sources || []  (JS then calls .length / .map on whatever that is)
    let sources: &Vec<Value> = match &registry {
        Value::Null => emit("", 1), // null.sources -> TypeError
        Value::Object(o) => match o.get("sources") {
            Some(Value::Array(a)) if !a.is_empty() => a,
            Some(Value::Array(_)) => return,
            Some(v) if !js_truthy(v) => return,
            Some(Value::Object(m)) if m.get("length").and_then(Value::as_f64) == Some(0.0) => return,
            None => return,
            Some(_) => emit("", 1), // truthy non-array: .map is not a function
        },
        _ => return,
    };

    let mut results: Vec<(Option<&Value>, Option<String>)> = Vec::new();
    for s in sources {
        if s.is_null() {
            emit("", 1); // s.label on null
        }
        match extract_version(s, &root) {
            Ok(v) => results.push((s.get("file"), v)),
            Err(()) => emit("", 1),
        }
    }
    let mut unique: Vec<&str> = Vec::new();
    let mut present = 0;
    for v in results.iter().filter_map(|r| r.1.as_deref()) {
        present += 1;
        if !unique.contains(&v) {
            unique.push(v);
        }
    }
    if present == 0 || unique.len() == 1 {
        return;
    }

    let mut lines = vec![format!(
        "⚠ version drift — {} values across {present} files:",
        unique.len()
    )];
    for (file, ver) in &results {
        let f = file.map_or_else(|| "undefined".to_string(), js_string);
        lines.push(match ver {
            Some(v) => format!("  {v:<14} {f}"),
            None => format!("  (not found)   {f}"),
        });
    }
    lines.push(String::new());
    lines.push("Fix: run /elephant changelog (or manually edit files to agree), then push again.".into());
    let msg = serde_json::to_string(&lines.join("\n")).unwrap_or_default();
    // key order matters: build by hand, serde_json::Value would sort keys
    emit(
        &format!(
            "{{\"hookSpecificOutput\":{{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"deny\",\"permissionDecisionReason\":{msg}}},\"systemMessage\":{msg}}}\n"
        ),
        0,
    );
}

// ------------------------------------------------------- JS regex (flags: m)

mod jsre {
    //! Backtracking matcher with ECMAScript (non-unicode, Annex B) semantics over UTF-16 units.
    type R<T> = Result<T, ()>;
    type Caps = Vec<Option<(usize, usize)>>;
    type Cont<'a> = &'a mut dyn FnMut(usize, &mut Caps) -> bool;

    const INF: usize = usize::MAX;

    fn ch(c: char) -> u16 {
        c as u16
    }
    fn is_w(u: u16) -> bool {
        u < 128 && super::is_word(u as u8 as char)
    }
    fn is_sp(u: u16) -> bool {
        char::from_u32(u32::from(u)).is_some_and(super::js_space)
    }
    fn is_lt(u: u16) -> bool {
        matches!(u, 10 | 13 | 0x2028 | 0x2029)
    }

    enum Item {
        Range(u16, u16),
        Digit(bool),
        Word(bool),
        Space(bool),
    }
    struct Class {
        neg: bool,
        items: Vec<Item>,
    }
    impl Class {
        fn matches(&self, u: u16) -> bool {
            self.items.iter().any(|it| match it {
                Item::Range(a, b) => *a <= u && u <= *b,
                Item::Digit(n) => (48..=57).contains(&u) != *n,
                Item::Word(n) => is_w(u) != *n,
                Item::Space(n) => is_sp(u) != *n,
            }) != self.neg
        }
    }
    struct Rep {
        n: Node,
        min: usize,
        max: usize,
        greedy: bool,
        lo: usize,
        hi: usize,
    }
    enum Node {
        Empty,
        Char(u16),
        Any,
        Class(Class),
        Start,
        End,
        WordB(bool),
        Group(Box<Node>, usize),
        Backref(usize),
        Named(String),
        Seq(Vec<Node>),
        Alt(Vec<Node>),
        Repeat(Box<Rep>),
        Look { behind: bool, neg: bool, n: Box<Node> },
    }

    pub struct Re {
        node: Node,
        ncaps: usize,
        names: Vec<(String, usize)>,
    }

    struct P<'a> {
        s: &'a [u16],
        i: usize,
        ncap: usize,
        total: usize,
        named: bool,
        names: Vec<(String, usize)>,
        refs: Vec<String>,
    }

    fn prescan(s: &[u16]) -> (usize, bool) {
        let (mut i, mut n, mut named, mut in_class) = (0, 0, false, false);
        while i < s.len() {
            let c = s[i];
            if c == ch('\\') {
                i += 2;
                continue;
            }
            if in_class {
                in_class = c != ch(']');
            } else if c == ch('[') {
                in_class = true;
            } else if c == ch('(') {
                if s.get(i + 1) == Some(&ch('?')) {
                    if s.get(i + 2) == Some(&ch('<'))
                        && !matches!(s.get(i + 3), Some(&x) if x == ch('=') || x == ch('!'))
                    {
                        n += 1;
                        named = true;
                    }
                } else {
                    n += 1;
                }
            }
            i += 1;
        }
        (n, named)
    }

    fn hex(c: u16) -> Option<u32> {
        char::from_u32(u32::from(c))?.to_digit(16)
    }

    impl P<'_> {
        fn peek(&self) -> Option<char> {
            self.s.get(self.i).and_then(|&u| char::from_u32(u32::from(u)))
        }
        fn eat(&mut self, c: char) -> bool {
            if self.s.get(self.i) == Some(&ch(c)) {
                self.i += 1;
                true
            } else {
                false
            }
        }
        fn expect(&mut self, c: char) -> R<()> {
            if self.eat(c) { Ok(()) } else { Err(()) }
        }

        fn disj(&mut self) -> R<Node> {
            let mut alts = vec![self.alt()?];
            while self.eat('|') {
                alts.push(self.alt()?);
            }
            Ok(if alts.len() == 1 { alts.pop().unwrap_or(Node::Empty) } else { Node::Alt(alts) })
        }

        fn alt(&mut self) -> R<Node> {
            let mut items = Vec::new();
            while self.i < self.s.len() && self.s[self.i] != ch('|') && self.s[self.i] != ch(')') {
                items.push(self.term()?);
            }
            Ok(match items.len() {
                0 => Node::Empty,
                1 => items.pop().unwrap_or(Node::Empty),
                _ => Node::Seq(items),
            })
        }

        /// `{n}`, `{n,}`, `{n,m}` at self.i -> (min, max, end)
        fn braces(&self) -> Option<(usize, usize, usize)> {
            if self.s.get(self.i) != Some(&ch('{')) {
                return None;
            }
            let num = |mut j: usize| -> (Option<usize>, usize) {
                let st = j;
                let mut v: usize = 0;
                while let Some(d) = self.s.get(j).and_then(|&u| char::from_u32(u32::from(u))).and_then(|c| c.to_digit(10)) {
                    v = v.saturating_mul(10).saturating_add(d as usize);
                    j += 1;
                }
                (if j > st { Some(v) } else { None }, j)
            };
            let (a, j) = num(self.i + 1);
            let a = a?;
            if self.s.get(j) == Some(&ch('}')) {
                return Some((a, a, j + 1));
            }
            if self.s.get(j) != Some(&ch(',')) {
                return None;
            }
            let (b, j) = num(j + 1);
            (self.s.get(j) == Some(&ch('}'))).then(|| (a, b.unwrap_or(INF), j + 1))
        }

        fn quant(&mut self) -> R<Option<(usize, usize, bool)>> {
            let (min, max) = match self.peek() {
                Some('*') => {
                    self.i += 1;
                    (0, INF)
                }
                Some('+') => {
                    self.i += 1;
                    (1, INF)
                }
                Some('?') => {
                    self.i += 1;
                    (0, 1)
                }
                Some('{') => match self.braces() {
                    Some((a, b, e)) => {
                        if a > b {
                            return Err(());
                        }
                        self.i = e;
                        (a, b)
                    }
                    None => return Ok(None),
                },
                _ => return Ok(None),
            };
            let greedy = !self.eat('?');
            Ok(Some((min, max, greedy)))
        }

        fn term(&mut self) -> R<Node> {
            let c = self.s[self.i];
            let lo = self.ncap + 1;
            let (atom, quantifiable) = match char::from_u32(u32::from(c)) {
                Some('^') => {
                    self.i += 1;
                    (Node::Start, false)
                }
                Some('$') => {
                    self.i += 1;
                    (Node::End, false)
                }
                Some('(') => self.group()?,
                Some('.') => {
                    self.i += 1;
                    (Node::Any, true)
                }
                Some('[') => {
                    self.i += 1;
                    (Node::Class(self.class()?), true)
                }
                Some('\\') => {
                    self.i += 1;
                    self.escape()?
                }
                Some('*' | '+' | '?') => return Err(()),
                Some('{') if self.braces().is_some() => return Err(()),
                _ => {
                    self.i += 1;
                    (Node::Char(c), true)
                }
            };
            let hi = self.ncap + 1;
            if !quantifiable {
                if matches!(self.peek(), Some('*' | '+' | '?')) || (self.peek() == Some('{') && self.braces().is_some()) {
                    return Err(());
                }
                return Ok(atom);
            }
            Ok(match self.quant()? {
                None => atom,
                Some((min, max, greedy)) => Node::Repeat(Box::new(Rep { n: atom, min, max, greedy, lo, hi })),
            })
        }

        fn group(&mut self) -> R<(Node, bool)> {
            self.i += 1; // (
            if !self.eat('?') {
                self.ncap += 1;
                let idx = self.ncap;
                let n = self.disj()?;
                self.expect(')')?;
                return Ok((Node::Group(Box::new(n), idx), true));
            }
            match self.peek() {
                Some(':') => {
                    self.i += 1;
                    let n = self.disj()?;
                    self.expect(')')?;
                    Ok((n, true))
                }
                Some(c @ ('=' | '!')) => {
                    self.i += 1;
                    let n = self.disj()?;
                    self.expect(')')?;
                    Ok((Node::Look { behind: false, neg: c == '!', n: Box::new(n) }, true))
                }
                Some('<') => {
                    self.i += 1;
                    if let Some(c @ ('=' | '!')) = self.peek() {
                        self.i += 1;
                        let n = self.disj()?;
                        self.expect(')')?;
                        return Ok((Node::Look { behind: true, neg: c == '!', n: Box::new(n) }, false));
                    }
                    let name = self.name()?;
                    if self.names.iter().any(|(n, _)| *n == name) {
                        return Err(());
                    }
                    self.ncap += 1;
                    let idx = self.ncap;
                    self.names.push((name, idx));
                    let n = self.disj()?;
                    self.expect(')')?;
                    Ok((Node::Group(Box::new(n), idx), true))
                }
                _ => Err(()),
            }
        }

        /// identifier up to and including `>`
        fn name(&mut self) -> R<String> {
            let mut name = String::new();
            loop {
                let c = self.peek().ok_or(())?;
                self.i += 1;
                if c == '>' {
                    break;
                }
                let ok = c == '_' || c == '$' || c.is_ascii_alphabetic() || (!name.is_empty() && c.is_ascii_digit());
                if !ok {
                    return Err(());
                }
                name.push(c);
            }
            if name.is_empty() { Err(()) } else { Ok(name) }
        }

        fn oct(&mut self, first: u32) -> u16 {
            // legacy octal escape; first digit already consumed
            let mut v = first;
            let max_extra = if first <= 3 { 2 } else { 1 };
            for _ in 0..max_extra {
                match self.peek().and_then(|c| c.to_digit(8)) {
                    Some(d) => {
                        v = v * 8 + d;
                        self.i += 1;
                    }
                    None => break,
                }
            }
            v as u16
        }

        fn simple_escape(c: char) -> Option<u16> {
            Some(match c {
                't' => 9,
                'n' => 10,
                'v' => 11,
                'f' => 12,
                'r' => 13,
                _ => return None,
            })
        }

        /// escapes shared by pattern and class: x, u, c; None = not one of those
        fn hex_escape(&mut self, c: char, in_class: bool) -> Option<u16> {
            match c {
                'x' => {
                    if let (Some(a), Some(b)) = (self.s.get(self.i).and_then(|&u| hex(u)), self.s.get(self.i + 1).and_then(|&u| hex(u))) {
                        self.i += 2;
                        return Some((a * 16 + b) as u16);
                    }
                    Some(ch('x'))
                }
                'u' => {
                    let d: Vec<u32> = (0..4).filter_map(|k| self.s.get(self.i + k).and_then(|&u| hex(u))).collect();
                    if d.len() == 4 {
                        self.i += 4;
                        return Some(d.iter().fold(0, |a, b| a * 16 + b) as u16);
                    }
                    Some(ch('u'))
                }
                'c' => {
                    if let Some(l) = self.peek().filter(|l| l.is_ascii_alphabetic() || (in_class && (l.is_ascii_digit() || *l == '_'))) {
                        self.i += 1;
                        return Some(l as u16 % 32);
                    }
                    self.i -= 1; // `\c` alone: backslash literal, `c` is parsed next
                    Some(ch('\\'))
                }
                _ => None,
            }
        }

        fn escape(&mut self) -> R<(Node, bool)> {
            let u = *self.s.get(self.i).ok_or(())?;
            self.i += 1;
            let Some(c) = char::from_u32(u32::from(u)) else { return Ok((Node::Char(u), true)) };
            let set = |it| (Node::Class(Class { neg: false, items: vec![it] }), true);
            Ok(match c {
                'd' => set(Item::Digit(false)),
                'D' => set(Item::Digit(true)),
                'w' => set(Item::Word(false)),
                'W' => set(Item::Word(true)),
                's' => set(Item::Space(false)),
                'S' => set(Item::Space(true)),
                'b' => (Node::WordB(false), false),
                'B' => (Node::WordB(true), false),
                '0'..='9' => {
                    if c == '0' && !self.peek().is_some_and(|d| d.is_ascii_digit()) {
                        return Ok((Node::Char(0), true));
                    }
                    if c != '0' {
                        let (mut j, mut n) = (self.i, c.to_digit(10).unwrap_or(0) as usize);
                        while let Some(d) = self.s.get(j).and_then(|&u| char::from_u32(u32::from(u))).and_then(|x| x.to_digit(10)) {
                            n = n.saturating_mul(10).saturating_add(d as usize);
                            j += 1;
                        }
                        if n <= self.total {
                            self.i = j;
                            return Ok((Node::Backref(n), true));
                        }
                    }
                    match c.to_digit(8) {
                        Some(d) => (Node::Char(self.oct(d)), true),
                        None => (Node::Char(c as u16), true),
                    }
                }
                'k' if self.named => {
                    self.expect('<')?;
                    let name = self.name()?;
                    self.refs.push(name.clone());
                    (Node::Named(name), true)
                }
                _ => (Node::Char(Self::simple_escape(c).or_else(|| self.hex_escape(c, false)).unwrap_or(u)), true),
            })
        }

        fn class_atom(&mut self) -> R<Result<u16, Item>> {
            let u = *self.s.get(self.i).ok_or(())?;
            self.i += 1;
            if u != ch('\\') {
                return Ok(Ok(u));
            }
            let cu = *self.s.get(self.i).ok_or(())?;
            self.i += 1;
            let Some(c) = char::from_u32(u32::from(cu)) else { return Ok(Ok(cu)) };
            Ok(match c {
                'd' => Err(Item::Digit(false)),
                'D' => Err(Item::Digit(true)),
                'w' => Err(Item::Word(false)),
                'W' => Err(Item::Word(true)),
                's' => Err(Item::Space(false)),
                'S' => Err(Item::Space(true)),
                'b' => Ok(8),
                '0'..='7' => Ok(match c.to_digit(8) {
                    Some(d) => self.oct(d),
                    None => 0,
                }),
                _ => Ok(Self::simple_escape(c).or_else(|| self.hex_escape(c, true)).unwrap_or(cu)),
            })
        }

        fn class(&mut self) -> R<Class> {
            let neg = self.eat('^');
            let mut items = Vec::new();
            loop {
                if self.i >= self.s.len() {
                    return Err(());
                }
                if self.eat(']') {
                    break;
                }
                let a = self.class_atom()?;
                let is_range = self.s.get(self.i) == Some(&ch('-')) && self.s.get(self.i + 1).is_some_and(|&n| n != ch(']'));
                if !is_range {
                    items.push(match a {
                        Ok(u) => Item::Range(u, u),
                        Err(it) => it,
                    });
                    continue;
                }
                self.i += 1;
                let b = self.class_atom()?;
                match (a, b) {
                    (Ok(x), Ok(y)) => {
                        if x > y {
                            return Err(());
                        }
                        items.push(Item::Range(x, y));
                    }
                    (a, b) => {
                        // Annex B: a class escape on either side makes `-` a literal
                        for part in [a, Ok(ch('-')), b] {
                            items.push(match part {
                                Ok(u) => Item::Range(u, u),
                                Err(it) => it,
                            });
                        }
                    }
                }
            }
            Ok(Class { neg, items })
        }
    }

    struct Mt<'a> {
        s: &'a [u16],
        names: &'a [(String, usize)],
        /// address of a local at the start of the search; recursion deeper than `limit`
        /// bytes aborts the match (JS would match; we return "no match" instead of crashing)
        base: usize,
        limit: usize,
        overflow: std::cell::Cell<bool>,
    }

    impl Mt<'_> {
        fn single(&self, n: &Node, u: u16) -> Option<bool> {
            match n {
                Node::Char(c) => Some(*c == u),
                Node::Any => Some(!is_lt(u)),
                Node::Class(cl) => Some(cl.matches(u)),
                _ => None,
            }
        }

        fn m(&self, n: &Node, i: usize, c: &mut Caps, k: Cont) -> bool {
            let marker = 0u8;
            if self.overflow.get() || self.base.abs_diff(std::ptr::addr_of!(marker) as usize) > self.limit {
                self.overflow.set(true);
                return false;
            }
            let s = self.s;
            match n {
                Node::Empty => k(i, c),
                Node::Char(_) | Node::Any | Node::Class(_) => {
                    i < s.len() && self.single(n, s[i]) == Some(true) && k(i + 1, c)
                }
                Node::Start => (i == 0 || is_lt(s[i - 1])) && k(i, c),
                Node::End => (i == s.len() || is_lt(s[i])) && k(i, c),
                Node::WordB(neg) => {
                    let a = i > 0 && is_w(s[i - 1]);
                    let b = i < s.len() && is_w(s[i]);
                    ((a != b) != *neg) && k(i, c)
                }
                Node::Group(inner, idx) => self.m(inner, i, c, &mut |j, c2| {
                    let prev = c2[*idx];
                    c2[*idx] = Some((i, j));
                    if k(j, c2) {
                        true
                    } else {
                        c2[*idx] = prev;
                        false
                    }
                }),
                Node::Backref(idx) => self.backref(c[*idx], i, c, k),
                Node::Named(name) => {
                    let idx = self.names.iter().find(|(n, _)| n == name).map_or(0, |x| x.1);
                    self.backref(c[idx], i, c, k)
                }
                Node::Seq(items) => self.seq(items, i, c, k),
                Node::Alt(alts) => {
                    for a in alts {
                        if self.m(a, i, c, k) {
                            return true;
                        }
                    }
                    false
                }
                Node::Repeat(r) => {
                    if self.single(&r.n, 0).is_some() {
                        let mut cnt = 0;
                        while cnt < r.max && i + cnt < s.len() && self.single(&r.n, s[i + cnt]) == Some(true) {
                            cnt += 1;
                        }
                        if cnt < r.min {
                            return false;
                        }
                        if r.greedy {
                            (r.min..=cnt).rev().any(|t| k(i + t, c))
                        } else {
                            (r.min..=cnt).any(|t| k(i + t, c))
                        }
                    } else {
                        self.rep(r, r.min, r.max, i, c, k)
                    }
                }
                Node::Look { behind, neg, n } => {
                    let saved = c.clone();
                    let ok = if *behind {
                        (0..=i).rev().any(|j| self.m(n, j, c, &mut |e, _| e == i))
                    } else {
                        self.m(n, i, c, &mut |_, _| true)
                    };
                    if *neg {
                        *c = saved;
                        !ok && k(i, c)
                    } else if ok && k(i, c) {
                        true
                    } else {
                        *c = saved;
                        false
                    }
                }
            }
        }

        fn backref(&self, cap: Option<(usize, usize)>, i: usize, c: &mut Caps, k: Cont) -> bool {
            match cap {
                None => k(i, c),
                Some((a, b)) => {
                    let len = b - a;
                    i + len <= self.s.len() && self.s[a..b] == self.s[i..i + len] && k(i + len, c)
                }
            }
        }

        fn seq(&self, items: &[Node], i: usize, c: &mut Caps, k: Cont) -> bool {
            match items.split_first() {
                None => k(i, c),
                Some((f, [])) => self.m(f, i, c, k),
                Some((f, rest)) => self.m(f, i, c, &mut |j, c2| self.seq(rest, j, c2, k)),
            }
        }

        /// ECMAScript RepeatMatcher: captures inside the body reset each iteration,
        /// an empty iteration beyond `min` fails.
        fn rep(&self, r: &Rep, min: usize, max: usize, i: usize, c: &mut Caps, k: Cont) -> bool {
            if max == 0 {
                return k(i, c);
            }
            let iter = |c: &mut Caps, k: Cont| -> bool {
                let saved: Vec<_> = c[r.lo..r.hi].to_vec();
                c[r.lo..r.hi].iter_mut().for_each(|x| *x = None);
                let ok = self.m(&r.n, i, c, &mut |j, c2| {
                    if min == 0 && j == i {
                        return false;
                    }
                    let nmax = if max == INF { INF } else { max - 1 };
                    self.rep(r, min.saturating_sub(1), nmax, j, c2, k)
                });
                if !ok {
                    c[r.lo..r.hi].copy_from_slice(&saved);
                }
                ok
            };
            if min > 0 {
                iter(c, k)
            } else if r.greedy {
                if iter(c, k) { true } else { k(i, c) }
            } else if k(i, c) {
                true
            } else {
                iter(c, k)
            }
        }
    }

    impl Re {
        pub fn new(p: &[u16]) -> Option<Re> {
            let (total, named) = prescan(p);
            let mut ps = P { s: p, i: 0, ncap: 0, total, named, names: Vec::new(), refs: Vec::new() };
            let node = ps.disj().ok()?;
            if ps.i != p.len() || ps.refs.iter().any(|r| !ps.names.iter().any(|(n, _)| n == r)) {
                return None;
            }
            Some(Re { node, ncaps: ps.ncap, names: ps.names })
        }

        /// Leftmost match (flag `m`); span of capture group 1 when it participated.
        pub fn group1(&self, s: &[u16], stack_budget: usize) -> Option<(usize, usize)> {
            let marker = 0u8;
            let mt = Mt {
                s,
                names: &self.names,
                base: std::ptr::addr_of!(marker) as usize,
                limit: stack_budget,
                overflow: std::cell::Cell::new(false),
            };
            let mut caps: Caps = vec![None; self.ncaps + 1];
            for start in 0..=s.len() {
                if mt.m(&self.node, start, &mut caps, &mut |_, _| true) {
                    return if mt.overflow.get() { None } else { caps.get(1).copied().flatten() };
                }
                if mt.overflow.get() {
                    return None;
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g1(pat: &str, text: &str) -> Option<String> {
        let p: Vec<u16> = pat.encode_utf16().collect();
        let t: Vec<u16> = text.encode_utf16().collect();
        let (a, b) = jsre::Re::new(&p)?.group1(&t, 100 << 20)?;
        Some(String::from_utf16_lossy(&t[a..b]))
    }

    #[test]
    fn engine_basics() {
        assert_eq!(g1(r#"^version\s*=\s*"([^"]+)""#, "x\nversion = \"1.2.3\"\n").as_deref(), Some("1.2.3"));
        assert_eq!(g1(r"(a+)(b)?", "caaab").as_deref(), Some("aaa"));
        assert_eq!(g1(r"(?:(a)|b)+", "ab"), None); // group reset per iteration
        assert_eq!(g1(r"(\d+)\.(?=x)", "1.2x").as_deref(), None);
        assert_eq!(g1(r"(a)\1", "aa").as_deref(), Some("a"));
        assert_eq!(g1(r"(", "a"), None);
        assert_eq!(g1(r"a{2,1}", "a"), None);
    }

    #[test]
    fn push_detection() {
        for (c, want) in [
            ("git push", true),
            ("git -C dir push origin", true),
            ("cd x && git push", true),
            ("git commit -m \"git push\"", false),
            ("git push --delete origin x", false),
            ("echo hi\ngit push", false),
            ("git pushx", false),
            ("git push-all", true),
        ] {
            assert_eq!(is_git_push(c), want, "{c}");
        }
    }

    #[test]
    fn safe_path_is_lexical() {
        assert_eq!(safe_path(Some(&Value::from("a/../b")), "/r").as_deref(), Some("/r/b"));
        assert_eq!(safe_path(Some(&Value::from("../b")), "/r"), None);
        assert_eq!(safe_path(Some(&Value::from(".")), "/r"), None);
        assert_eq!(safe_path(Some(&Value::from("/abs")), "/r"), None);
    }
}
