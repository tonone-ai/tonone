//! Port of team/form/scripts/design-lint/{parse,rules,design-lint}.js, restricted to
//! what the hook runs: tier "immediate" rules only (gradient-text, side-tab,
//! bounce-easing, low-contrast, tiny-text, pure-black-white, design-system-drift).
//! Advisory rules are CLI-only in JS and are not ported. All regexes are the JS
//! sources verbatim, run on the `jsre` engine over UTF-16 like V8 would.

use crate::hooks::warden_guard::jsre::{
    Regex, cap, is_js_space, js_trim, num_to_js, string_of, to_fixed, u16s,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

type U = Vec<u16>;

/// A JS exception inside a rule's detect(); the caller skips that rule.
pub struct Thrown;

// ── regex cache ──────────────────────────────────────────────────────────────

pub fn rx(src: &str, icase: bool) -> &'static Regex {
    static CACHE: OnceLock<Mutex<HashMap<(String, bool), &'static Regex>>> = OnceLock::new();
    let mut m = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = m.get(&(src.to_string(), icase)) {
        return r;
    }
    // Sources are literals from this file or escaped user text: a failure is a port bug.
    let r: &'static Regex = Box::leak(Box::new(Regex::new(src, icase).unwrap_or_else(|_| panic!("bad regex {src}"))));
    m.insert((src.to_string(), icase), r);
    r
}

pub fn test(src: &str, icase: bool, s: &str) -> bool {
    rx(src, icase).test(&u16s(s))
}

fn exec_str(src: &str, icase: bool, s: &str) -> Option<Vec<Option<String>>> {
    let u = u16s(s);
    let m = rx(src, icase).exec(&u, 0)?;
    Some((0..m.len()).map(|i| cap(&u, &m, i).map(string_of)).collect())
}

pub fn parse_float(s: &str) -> f64 {
    let t: Vec<char> = js_trim_start(s).chars().collect();
    let mut i = 0;
    if i < t.len() && (t[i] == '+' || t[i] == '-') {
        i += 1;
    }
    let rest: String = t[i..].iter().collect();
    if rest.starts_with("Infinity") {
        return if t.first() == Some(&'-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let mut digits = 0;
    while i < t.len() && t[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < t.len() && t[i] == '.' {
        let mut j = i + 1;
        let mut frac = 0;
        while j < t.len() && t[j].is_ascii_digit() {
            j += 1;
            frac += 1;
        }
        if digits > 0 || frac > 0 {
            i = j;
            digits += frac;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if i < t.len() && (t[i] == 'e' || t[i] == 'E') {
        let mut j = i + 1;
        if j < t.len() && (t[j] == '+' || t[j] == '-') {
            j += 1;
        }
        let ds = j;
        while j < t.len() && t[j].is_ascii_digit() {
            j += 1;
        }
        if j > ds {
            i = j;
        }
    }
    let lit: String = t[..i].iter().collect();
    lit.parse::<f64>().unwrap_or(f64::NAN)
}

fn js_trim_start(s: &str) -> &str {
    let mut idx = 0;
    for (b, ch) in s.char_indices() {
        let mut buf = [0u16; 2];
        let u = ch.encode_utf16(&mut buf);
        if u.len() == 1 && is_js_space(u[0]) {
            idx = b + ch.len_utf8();
        } else {
            return &s[b..];
        }
    }
    &s[idx..]
}

fn math_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

// ── parse.js ─────────────────────────────────────────────────────────────────

fn blank(s: &[u16]) -> U {
    s.iter().map(|&c| if c == 10 { 10 } else { 32 }).collect()
}

fn strip_comments(src: &[u16], ext: &str) -> U {
    let blank_all = |re: &Regex, t: &[u16]| {
        re.replace_all(t, |c| {
            let (a, b) = c[0].unwrap_or((0, 0));
            blank(&t[a..b])
        })
    };
    let mut out = blank_all(rx(r"\/\*[\s\S]*?\*\/", false), src);
    out = blank_all(rx(r"<!--[\s\S]*?-->", false), &out);
    if ext != ".css" {
        let o2 = out.clone();
        out = rx(r#"(^|[^:"'`\w\\(])(\/\/[^\n]*)"#, false).replace_all(&o2, |c| {
            let mut r: U = cap(&o2, c, 1).map(<[u16]>::to_vec).unwrap_or_default();
            r.extend(blank(cap(&o2, c, 2).unwrap_or(&[])));
            r
        });
    }
    out
}

/// [(text, start)] split on `sep` outside parens/brackets/braces/quotes.
fn split_top(s: &[u16], sep: u16) -> Vec<(U, usize)> {
    let mut out = vec![];
    let (mut depth, mut q) = (0i32, None::<u16>);
    let (mut cur, mut start): (U, usize) = (vec![], 0);
    for (i, &ch) in s.iter().enumerate() {
        if let Some(qc) = q {
            cur.push(ch);
            if ch == qc {
                q = None;
            }
            continue;
        }
        if ch == 0x22 || ch == 0x27 {
            q = Some(ch);
            cur.push(ch);
            continue;
        }
        if matches!(ch, 0x28 | 0x5B | 0x7B) {
            depth += 1;
        } else if matches!(ch, 0x29 | 0x5D | 0x7D) {
            depth -= 1;
        }
        if ch == sep && depth <= 0 {
            out.push((std::mem::take(&mut cur), start));
            start = i + 1;
            continue;
        }
        cur.push(ch);
    }
    if !js_trim(&string_of(&cur)).is_empty() {
        out.push((cur, start));
    }
    out
}

fn split_top_str(s: &str, sep: char) -> Vec<String> {
    split_top(&u16s(s), sep as u16).into_iter().map(|(t, _)| string_of(&t)).collect()
}

#[derive(Clone)]
pub struct Decl {
    pub prop: String,
    pub value: String,
    pub line: usize,
}

#[derive(Default)]
struct Decls {
    map: HashMap<String, String>,
    list: Vec<Decl>,
}

pub struct LineAt(Vec<usize>);
impl LineAt {
    fn new(src: &[u16]) -> Self {
        let mut v = vec![0];
        v.extend(src.iter().enumerate().filter(|(_, c)| **c == 10).map(|(i, _)| i + 1));
        LineAt(v)
    }
    pub fn at(&self, idx: usize) -> usize {
        // largest k with starts[k] <= idx
        self.0.partition_point(|&s| s <= idx).max(1)
    }
}

const PROP_RE: &str = r"^-{0,2}[a-z][a-z0-9-]*$";

fn parse_decls(body: &[u16], base_idx: Option<usize>, line_at: Option<&LineAt>, fallback: usize) -> Decls {
    let mut d = Decls::default();
    for (text, start) in split_top(body, b';' as u16) {
        let Some(i) = text.iter().position(|&c| c == b':' as u16) else { continue };
        if i < 1 {
            continue;
        }
        let prop = js_trim(&string_of(&text[..i])).to_lowercase();
        if !test(PROP_RE, false, &prop) {
            continue;
        }
        let rest = text[i + 1..].to_vec();
        let rest = match rx("!important", true).exec(&rest, 0) {
            Some(m) => {
                let (a, b) = m[0].unwrap_or((0, 0));
                [&rest[..a], &rest[b..]].concat()
            }
            None => rest,
        };
        let value = js_trim(&string_of(&rest));
        let lead = text.iter().position(|&c| !is_js_space(c)).unwrap_or(text.len());
        let line = match (line_at, base_idx) {
            (Some(la), Some(b)) => la.at(b + start + lead),
            _ => fallback,
        };
        d.map.insert(prop.clone(), value.clone());
        d.list.push(Decl { prop, value, line });
    }
    d
}

fn kebab(k: &str) -> String {
    k.chars().map(|c| if c.is_ascii_uppercase() { format!("-{}", c.to_ascii_lowercase()) } else { c.to_string() }).collect()
}

fn parse_style_object(expr: &[u16], line: usize) -> Decls {
    let mut inner = js_trim(&string_of(expr));
    while inner.starts_with('{') && inner.ends_with('}') {
        let u = u16s(&inner);
        inner = js_trim(&string_of(&u[1..u.len() - 1]));
    }
    let mut d = Decls::default();
    for (text, _) in split_top(&u16s(&inner), b',' as u16) {
        let Some(i) = text.iter().position(|&c| c == b':' as u16) else { continue };
        if i < 1 {
            continue;
        }
        let head = u16s(&js_trim(&string_of(&text[..i])));
        let head = rx(r#"^['"]|['"]$"#, false).replace_all(&head, |_| vec![]);
        let prop = kebab(&string_of(&head));
        let mut value = js_trim(&string_of(&text[i + 1..]));
        if let Some(m) = exec_str(r#"^(['"`])([\s\S]*)\1$"#, false, &value) {
            value = m[2].clone().unwrap_or_default();
        }
        if test(r"^-?\d+(\.\d+)?$", false, &value)
            && value != "0"
            && !test(
                r"^(line-height|opacity|z-index|flex|flex-grow|flex-shrink|font-weight|order|zoom|aspect-ratio|scale)$",
                false,
                &prop,
            )
        {
            value.push_str("px");
        }
        if !test(PROP_RE, false, &prop) {
            continue;
        }
        d.map.insert(prop.clone(), value.clone());
        d.list.push(Decl { prop, value, line });
    }
    d
}

// ── colors ───────────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

fn named(s: &str) -> Option<[f64; 4]> {
    Some(match s {
        "white" => [255.0, 255.0, 255.0, 1.0],
        "black" => [0.0, 0.0, 0.0, 1.0],
        "transparent" => [0.0, 0.0, 0.0, 0.0],
        "red" => [255.0, 0.0, 0.0, 1.0],
        "blue" => [0.0, 0.0, 255.0, 1.0],
        "green" => [0.0, 128.0, 0.0, 1.0],
        "purple" => [128.0, 0.0, 128.0, 1.0],
        "orange" => [255.0, 165.0, 0.0, 1.0],
        "yellow" => [255.0, 255.0, 0.0, 1.0],
        "pink" => [255.0, 192.0, 203.0, 1.0],
        "teal" => [0.0, 128.0, 128.0, 1.0],
        "gray" | "grey" => [128.0, 128.0, 128.0, 1.0],
        _ => return None,
    })
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [f64; 3] {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let k = |n: f64| (n + h / 30.0) % 12.0;
    let a = s * l.min(1.0 - l);
    let f = |n: f64| l - a * (-1.0f64).max((k(n) - 3.0).min((9.0 - k(n)).min(1.0)));
    [math_round(f(0.0) * 255.0), math_round(f(8.0) * 255.0), math_round(f(4.0) * 255.0)]
}

/// `Err` = JS would throw (a color named like an Object.prototype key).
pub fn parse_color(raw: &str) -> Result<Option<Color>, Thrown> {
    if raw.is_empty() {
        return Ok(None);
    }
    let s = js_trim(raw).to_lowercase();
    if let Some(m) = exec_str(r"^#([0-9a-f]{3,8})$", false, &s) {
        let mut h = m[1].clone().unwrap_or_default();
        if h.len() == 3 || h.len() == 4 {
            h = h.chars().flat_map(|c| [c, c]).collect();
        }
        if h.len() != 6 && h.len() != 8 {
            return Ok(None);
        }
        let hx = |a: usize, b: usize| f64::from(u32::from_str_radix(&h[a..b], 16).unwrap_or(0));
        return Ok(Some(Color { r: hx(0, 2), g: hx(2, 4), b: hx(4, 6), a: if h.len() == 8 { hx(6, 8) / 255.0 } else { 1.0 } }));
    }
    if let Some(m) = exec_str(r"^(rgba?|hsla?)\(([^)]*)\)$", false, &s) {
        let inner = u16s(&m[2].clone().unwrap_or_default());
        let nums: Vec<String> = rx(r"-?\d*\.?\d+%?", false).match_all(&inner).iter().map(|c| string_of(cap(&inner, c, 0).unwrap_or(&[]))).collect();
        if nums.len() < 3 {
            return Ok(None);
        }
        let n: Vec<f64> = nums.iter().map(|x| if x.ends_with('%') { parse_float(x) / 100.0 } else { parse_float(x) }).collect();
        let alpha = if nums.len() > 3 { n[3] } else { 1.0 };
        if m[1].as_deref().is_some_and(|x| x.starts_with("rgb")) {
            let sc = |i: usize| if nums[i].ends_with('%') { n[i] * 255.0 } else { n[i] };
            return Ok(Some(Color { r: math_round(sc(0)), g: math_round(sc(1)), b: math_round(sc(2)), a: alpha }));
        }
        let [r, g, b] = hsl_to_rgb(n[0], n[1], n[2]);
        return Ok(Some(Color { r, g, b, a: alpha }));
    }
    if s == "constructor" || s == "__proto__" {
        return Err(Thrown); // NAMED[s] is a function/object: array destructuring throws
    }
    Ok(named(&s).map(|[r, g, b, a]| Color { r, g, b, a }))
}

fn luminance(c: &Color) -> f64 {
    let f = |v: f64| {
        let v = v / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}

fn contrast(a: &Color, b: &Color) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn chroma(c: &Color) -> f64 {
    (c.r.max(c.g).max(c.b) - c.r.min(c.g).min(c.b)) / 255.0
}

pub fn to_px(v: &str) -> Option<f64> {
    let m = exec_str(r"^(-?\d*\.?\d+)(px|rem|em)?$", false, &js_trim(v))?;
    let n = parse_float(m[1].as_deref().unwrap_or(""));
    Some(match m[2].as_deref() {
        Some("rem") | Some("em") => n * 16.0,
        _ => n,
    })
}

// ── context ──────────────────────────────────────────────────────────────────

pub struct Node {
    pub is_tag: bool,
    pub tag: String,
    pub selector: String,
    pub classes: Vec<String>,
    decls: HashMap<String, String>,
    decl_list: Vec<Decl>,
    pub line: usize,
}

impl Node {
    fn decl(&self, k: &str) -> &str {
        self.decls.get(k).map_or("", String::as_str)
    }
    fn first_truthy(&self, keys: &[&str]) -> &str {
        keys.iter().map(|k| self.decl(k)).find(|v| !v.is_empty()).unwrap_or("")
    }
}

pub struct DesignMd {
    pub hex: HashSet<String>,
}

pub struct Ctx {
    pub file: String,
    pub clean: U,
    pub line_at: LineAt,
    pub nodes: Vec<Node>,
    pub design_md: Option<DesignMd>,
}

fn brace_src() -> String {
    let br0 = r"[^{}]*".to_string();
    let br1 = format!(r"(?:[^{{}}]|\{{{br0}\}})*");
    let br2 = format!(r"(?:[^{{}}]|\{{{br1}\}})*");
    format!(r"\{{{br2}\}}")
}

fn extract_classes(attrs: &[u16]) -> Vec<String> {
    let brace = brace_src();
    let class_attr = format!(r#"(?:^|\s)(?::?class(?:Name)?|class:list)\s*=\s*("[^"]*"|'[^']*'|{brace})"#);
    let mut all: Vec<String> = vec![];
    for m in rx(&class_attr, false).match_all(attrs) {
        let v = cap(attrs, &m, 1).unwrap_or(&[]);
        let text: U = if v.first() == Some(&0x7B) {
            let lits = rx(r#""[^"]*"|'[^']*'|`[^`]*`"#, false).match_all(v);
            let parts: Vec<U> = lits
                .iter()
                .map(|c| {
                    let l = cap(v, c, 0).unwrap_or(&[]);
                    let inner = &l[1..l.len() - 1];
                    rx(r"\$\{[^}]*\}", false).replace_all(inner, |_| vec![32])
                })
                .collect();
            parts.join(&32u16)
        } else {
            v[1..v.len() - 1].to_vec()
        };
        for c in text.split(|&c| is_js_space(c)) {
            if !c.is_empty() {
                all.push(string_of(c));
            }
        }
    }
    all.into_iter().filter(|c| !is_variant(c)).collect()
}

fn is_variant(c: &str) -> bool {
    let u = u16s(c);
    rx(r"\[[^\]]*\]", false).replace_all(&u, |_| vec![]).contains(&(b':' as u16))
}

pub fn build_context(file: &str, src: &[u16], ext: &str) -> Ctx {
    let clean = strip_comments(src, ext);
    let line_at = LineAt::new(src);
    let mut nodes: Vec<Node> = vec![];
    let is_style = matches!(ext, ".css" | ".scss");

    let add_css = |text: &[u16], base: usize, nodes: &mut Vec<Node>| {
        for m in rx(r"([^{}]*)\{([^{}]*)\}", false).match_all(text) {
            let (mstart, _) = m[0].unwrap_or((0, 0));
            let m1 = cap(text, &m, 1).unwrap_or(&[]);
            let cut = m1.iter().rposition(|&c| c == b';' as u16).map_or(0, |p| p + 1);
            let sel = &m1[cut..];
            let selector = js_trim(&string_of(sel));
            if selector.is_empty() || test(r"^@(font-face|keyframes|page|property)", true, &selector) {
                continue;
            }
            let lead = sel.iter().position(|&c| !is_js_space(c)).unwrap_or(sel.len());
            let idx = base + mstart + cut + lead;
            let body_idx = base + mstart + m1.len() + 1;
            let d = parse_decls(cap(text, &m, 2).unwrap_or(&[]), Some(body_idx), Some(&line_at), 0);
            let su = u16s(&selector);
            let classes = rx(r"\.[\w-]+", false).match_all(&su).iter().map(|c| string_of(&cap(&su, c, 0).unwrap_or(&[])[1..])).collect();
            nodes.push(Node { is_tag: false, tag: String::new(), selector, classes, decls: d.map, decl_list: d.list, line: line_at.at(idx) });
        }
    };

    let mut markup: U = clean.clone();
    if is_style {
        add_css(&clean, 0, &mut nodes);
        markup = vec![];
    } else {
        if ext != ".tsx" && ext != ".jsx" {
            let m0 = markup.clone();
            markup = rx(r"<script\b[^>]*>[\s\S]*?<\/script>", true).replace_all(&m0, |c| {
                let (a, b) = c[0].unwrap_or((0, 0));
                blank(&m0[a..b])
            });
        }
        let m0 = markup.clone();
        markup = rx(r"(<style\b[^>]*>)([\s\S]*?)(<\/style>)", true).replace_all(&m0, |c| {
            let (off, _) = c[0].unwrap_or((0, 0));
            let a = cap(&m0, c, 1).unwrap_or(&[]);
            let body = cap(&m0, c, 2).unwrap_or(&[]);
            let cl = cap(&m0, c, 3).unwrap_or(&[]);
            add_css(body, off + a.len(), &mut nodes);
            [a, &blank(body), cl].concat()
        });
    }

    if !markup.is_empty() {
        let brace = brace_src();
        let attr_piece = format!(r#""[^"]*"|'[^']*'|{brace}|[^>"'{{}}]"#);
        let tag_src = format!(r"<(\/?)([A-Za-z][\w.:-]*)((?:{attr_piece}){{0,4000}})>");
        let style_src = format!(r#"(?:^|\s):?style\s*=\s*("[^"]*"|'[^']*'|{brace})"#);
        let (re, style_re) = (rx(&tag_src, false), rx(&style_src, false));
        let mut last = 0;
        while last <= markup.len() {
            let Some(m) = re.exec(&markup, last) else { break };
            let (mstart, mend) = m[0].unwrap_or((0, 0));
            last = if mend == mstart { mend + 1 } else { mend };
            if !cap(&markup, &m, 1).unwrap_or(&[]).is_empty() {
                continue; // closing tag
            }
            let name = string_of(cap(&markup, &m, 2).unwrap_or(&[]));
            let attrs = cap(&markup, &m, 3).unwrap_or(&[]);
            let lname = name.to_lowercase();
            let base = extract_classes(attrs);
            let line = line_at.at(mstart);
            let mut d = Decls::default();
            if let Some(sm) = style_re.exec(attrs, 0) {
                let v = cap(attrs, &sm, 1).unwrap_or(&[]);
                d = if v.first() == Some(&0x7B) {
                    parse_style_object(v, line)
                } else {
                    parse_decls(&v[1..v.len() - 1], None, None, line)
                };
                if v.first() == Some(&0x22) || v.first() == Some(&0x27) {
                    let tail = &v[1..];
                    if rx(r"^\s*\{", false).test(tail) {
                        d = parse_style_object(&v[1..v.len() - 1], line);
                    }
                }
            }
            let selector = format!("{}{}", lname, if base.is_empty() { String::new() } else { format!(".{}", base.join(".")) });
            nodes.push(Node { is_tag: true, tag: lname, selector, classes: base, decls: d.map, decl_list: d.list, line });
        }
    }
    Ctx { file: file.to_string(), clean, line_at, nodes, design_md: None }
}

// ── rules.js helpers ─────────────────────────────────────────────────────────

const NEUTRAL: &str = "gray|slate|zinc|neutral|stone|white|black|transparent|current|inherit";
const SEMANTIC: &str = "accent|primary|brand|secondary|success|warning|danger|error|info|blue|red|green|purple|indigo|violet|orange|amber|yellow|teal|cyan|pink|rose|emerald|lime|sky|fuchsia";
const CARDISH: &str = r"card|callout|alert|notice|banner|toast|\btip\b|\bnote\b|panel|message|tile|stat|admonition";
const SIDE_EXEMPT: &str = r"quote|\bnav|menu|sidebar|tabs?\b|toc|breadcrumb|timeline|stepper|prose|\bcode\b|\bpre\b|\bli\b|details|summary";

fn has_cls(n: &Node, re: &str) -> bool {
    n.classes.iter().any(|c| test(re, false, c))
}

fn sel(n: &Node) -> String {
    format!("{} {} {}", n.tag, n.selector, n.classes.join(" ")).to_lowercase()
}

fn pure(c: Option<Color>, v: f64) -> bool {
    c.is_some_and(|c| c.a == 1.0 && c.r == v && c.g == v && c.b == v)
}

fn color_of(n: &Node, fg: bool) -> Result<Option<Color>, Thrown> {
    if fg {
        if let Some(c) = parse_color(n.decl("color"))? {
            return Ok(Some(c));
        }
        for k in &n.classes {
            if let Some(m) = exec_str(r"^text-(?:\[(#[0-9a-fA-F]{3,8})\]|(white|black))$", false, k) {
                return parse_color(m[1].as_deref().or(m[2].as_deref()).unwrap_or(""));
            }
        }
        return Ok(None);
    }
    if let Some(c) = parse_color(n.decl("background-color"))? {
        return Ok(Some(c));
    }
    if let Some(c) = parse_color(n.decl("background"))? {
        return Ok(Some(c));
    }
    for k in &n.classes {
        if let Some(m) = exec_str(r"^bg-(?:\[(#[0-9a-fA-F]{3,8})\]|(white|black))$", false, k) {
            return parse_color(m[1].as_deref().or(m[2].as_deref()).unwrap_or(""));
        }
    }
    Ok(None)
}

fn font_px(n: &Node) -> Option<f64> {
    let v = n.decl("font-size");
    if !v.is_empty() {
        return to_px(v);
    }
    for k in &n.classes {
        if let Some(m) = exec_str(r"^text-\[(\d*\.?\d+)(px|rem)\]$", false, k) {
            return to_px(&format!("{}{}", m[1].as_deref().unwrap_or(""), m[2].as_deref().unwrap_or("")));
        }
    }
    None
}

fn has_radius(n: &Node) -> bool {
    let r = n.decl("border-radius");
    if !r.is_empty() && !test(r"^0(px|rem)?$", false, &js_trim(r)) {
        return true;
    }
    has_cls(n, r"^rounded(?!-none)(-|$)")
}

fn color_is_accent(tok: &str) -> Result<bool, Thrown> {
    if let Some(c) = parse_color(tok)? {
        return Ok(c.a > 0.3 && chroma(&c) >= 0.15);
    }
    if let Some(v) = exec_str(r"^var\(\s*--([\w-]+)", false, tok) {
        let name = v[1].as_deref().unwrap_or("");
        return Ok(test(SEMANTIC, true, name) && !test(r"border|muted|neutral|gray|grey|subtle", false, name));
    }
    Ok(false)
}

fn side_tab_width(n: &Node) -> Result<Option<(f64, bool)>, Thrown> {
    for p in ["border-left", "border-inline-start"] {
        let v = n.decl(p);
        if v.is_empty() {
            continue;
        }
        let toks: Vec<String> = split_top_str(v, ' ').iter().map(|t| js_trim(t)).filter(|t| !t.is_empty()).collect();
        let w = toks.iter().map(|t| to_px(t)).find(Option::is_some).flatten();
        let mut accent = false;
        for t in &toks {
            if color_is_accent(t)? {
                accent = true;
                break;
            }
        }
        if let Some(w) = w {
            return Ok(Some((w, accent)));
        }
    }
    for (pw, pc) in [("border-left-width", "border-left-color"), ("border-inline-start-width", "border-inline-start-color")] {
        let v = n.decl(pw);
        if !v.is_empty() {
            let w = to_px(v).filter(|w| *w != 0.0 && !w.is_nan()).unwrap_or(0.0);
            return Ok(Some((w, color_is_accent(n.decl(pc))?)));
        }
    }
    let mut w: Option<f64> = None;
    let mut accent = false;
    let neutral_re = format!(r"^border-(?:[ls]-)?(?!(?:{NEUTRAL})\b)([a-z]+)-\d{{2,3}}(?:/\d+)?$");
    for k in &n.classes {
        let m = exec_str(r"^border-[ls]-(\d+)$", false, k).or_else(|| exec_str(r"^border-[ls]-\[(\d+)px\]$", false, k));
        if let Some(m) = m {
            w = Some(parse_float(m[1].as_deref().unwrap_or("")));
        }
        if test(&neutral_re, false, k) {
            accent = true;
        }
        if test(r"^border-(?:[ls]-)?(primary|accent|brand|secondary|success|warning|danger|error|info)(?:-\d+)?$", false, k) {
            accent = true;
        }
    }
    Ok(w.map(|w| (w, accent)))
}

fn hex_norm(h: &str) -> Option<String> {
    let c = parse_color(h).ok().flatten()?;
    let x = |v: f64| {
        if v.is_nan() { "NaN".to_string() } else { format!("{:02x}", v as i64) }
    };
    Some(format!("{}{}{}", x(c.r), x(c.g), x(c.b)))
}

// ── rules ────────────────────────────────────────────────────────────────────

pub struct Hit {
    pub line: usize,
    pub message: Option<String>,
}
fn hit(line: usize) -> Hit {
    Hit { line, message: None }
}
fn hit_m(line: usize, m: String) -> Hit {
    Hit { line, message: Some(m) }
}

struct Rule {
    id: &'static str,
    message: &'static str,
    fix: &'static str,
    detect: fn(&Ctx) -> Result<Vec<Hit>, Thrown>,
}

fn gradient_text(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let mut out = vec![];
    for n in &ctx.nodes {
        let clip = test(r"\btext\b", false, n.first_truthy(&["background-clip", "-webkit-background-clip"]));
        let grad = test(r"gradient\(", false, n.first_truthy(&["background-image", "background"]));
        let tw_clip = has_cls(n, r"^bg-clip-text$");
        let tw_grad = has_cls(n, r"^(bg-gradient-|bg-linear-|bg-radial|bg-conic)") || (has_cls(n, r"^from-") && has_cls(n, r"^to-"));
        if (clip && grad) || (tw_clip && tw_grad) || (clip && tw_grad) || (tw_clip && grad) {
            out.push(hit(n.line));
        }
    }
    Ok(out)
}

fn side_tab(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let mut out = vec![];
    for n in &ctx.nodes {
        if test(r"^(blockquote|pre|code|li|nav|details|summary|td|th)$", false, &n.tag) {
            continue;
        }
        let s = sel(n);
        if test(SIDE_EXEMPT, false, &s) {
            continue;
        }
        let Some((w, accent)) = side_tab_width(n)? else { continue };
        if w <= 1.0 || !accent {
            continue;
        }
        if test(CARDISH, false, &s) || has_radius(n) {
            out.push(hit(n.line));
        }
    }
    Ok(out)
}

fn bounce_easing(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let mut out = vec![];
    for m in rx(r"cubic-bezier\(([^)]*)\)", false).match_all(&ctx.clean) {
        let inner = string_of(cap(&ctx.clean, &m, 1).unwrap_or(&[]));
        let n: Vec<f64> = inner.split(',').map(parse_float).collect();
        if n.len() == 4 && n.iter().all(|x| !x.is_nan()) && (n[1] > 1.0 || n[1] < 0.0 || n[3] > 1.0 || n[3] < 0.0) {
            out.push(hit(ctx.line_at.at(m[0].map_or(0, |x| x.0))));
        }
    }
    for n in &ctx.nodes {
        for d in &n.decl_list {
            if test(r"^(transition|animation)", false, &d.prop) && test(r"\b(bounce|elastic|overshoot)\b", true, &d.value) {
                out.push(hit(d.line));
            }
        }
        if has_cls(n, r"^ease-(bounce|elastic)") {
            out.push(hit(n.line));
        }
    }
    Ok(out)
}

fn low_contrast(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let mut out = vec![];
    for n in &ctx.nodes {
        if test(r"disabled|placeholder|selection|aria-disabled", true, &n.selector) {
            continue;
        }
        let fg = color_of(n, true)?;
        let bg = color_of(n, false)?;
        let (Some(fg), Some(bg)) = (fg, bg) else { continue };
        if fg.a < 1.0 || bg.a < 1.0 {
            continue;
        }
        let px = font_px(n);
        let large = px.is_some_and(|p| p >= 24.0) || has_cls(n, r"^text-(2xl|3xl|4xl|5xl|6xl|7xl|8xl|9xl)$");
        let need = if large { 3.0 } else { 4.5 };
        let r = contrast(&fg, &bg);
        if r < need {
            out.push(hit_m(n.line, format!("Contrast {}:1 < {}:1 (WCAG AA).", to_fixed(r, 2), num_to_js(need))));
        }
    }
    Ok(out)
}

fn tiny_text(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let mut out = vec![];
    for n in &ctx.nodes {
        if let Some(px) = font_px(n)
            && px > 0.0 && px < 10.0 && !test(r"^(sup|sub)$", false, &n.tag) {
                let rounded = parse_float(&to_fixed(px, 1));
                out.push(hit_m(n.line, format!("Font size {}px — illegible.", num_to_js(rounded))));
            }
    }
    Ok(out)
}

fn pure_black_white(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let mut out = vec![];
    for n in &ctx.nodes {
        let fg = color_of(n, true)?;
        let bg = color_of(n, false)?;
        if pure(fg, 0.0) && pure(bg, 255.0) {
            out.push(hit(n.line));
        } else if !n.is_tag && test(r"^(html|body|:root)$", false, &n.selector) && pure(fg, 0.0) {
            out.push(hit_m(n.line, "Pure #000 body text. Craft floor REFUSE.".into()));
        }
    }
    Ok(out)
}

fn design_system_drift(ctx: &Ctx) -> Result<Vec<Hit>, Thrown> {
    let Some(t) = &ctx.design_md else { return Ok(vec![]) };
    if t.hex.len() < 3 || test(
        r"(^|\/)(tokens?|theme|variables|palette|colors?|design-tokens)[^/]*\.(css|scss)$|tailwind\.config",
        true,
        &ctx.file.replace('\\', "/"),
    ) {
        return Ok(vec![]);
    }
    let mut out = vec![];
    let re = rx(r"#[0-9a-fA-F]{8}\b|#[0-9a-fA-F]{6}\b|#[0-9a-fA-F]{3,4}\b", false);
    let mut check = |text: &str, line: usize| {
        let u = u16s(text);
        for m in re.match_all(&u) {
            let lit = string_of(cap(&u, &m, 0).unwrap_or(&[]));
            let Some(h) = hex_norm(&lit) else { continue };
            if h == "ffffff" || h == "000000" || t.hex.contains(&h) {
                continue;
            }
            out.push(hit_m(line, format!("{lit} is not in DESIGN.md tokens.")));
        }
    };
    for n in &ctx.nodes {
        for d in &n.decl_list {
            if !d.prop.starts_with("--") {
                check(&d.value, d.line);
            }
        }
        for k in &n.classes {
            if test(r"\[#", false, k) {
                check(k, n.line);
            }
        }
    }
    Ok(out)
}

const RULES: [Rule; 7] = [
    Rule {
        id: "gradient-text",
        message: "Gradient text (background-clip:text over a gradient). Craft floor REFUSE.",
        fix: "Use a solid token color; keep emphasis in weight/size. Brief-mandated? note the deviation.",
        detect: gradient_text,
    },
    Rule {
        id: "side-tab",
        message: "Thick colored left border on a card/callout (side-tab accent).",
        fix: "Use a full hairline border, a tinted background, or an icon. Reserve left rules for blockquotes.",
        detect: side_tab,
    },
    Rule {
        id: "bounce-easing",
        message: "Overshooting/bouncy easing (cubic-bezier y outside 0..1, or bounce/elastic).",
        fix: "Use an ease-out curve (e.g. cubic-bezier(0.22, 1, 0.36, 1)); 100-300ms.",
        detect: bounce_easing,
    },
    Rule {
        id: "low-contrast",
        message: "Text/background contrast below WCAG AA.",
        fix: "Pick a text token that reaches 4.5:1 (3:1 for large text) on that surface.",
        detect: low_contrast,
    },
    Rule {
        id: "tiny-text",
        message: "Font size under 10px — illegible.",
        fix: "Use 12px+ (14-16px for body); 11-12px only for captions.",
        detect: tiny_text,
    },
    Rule {
        id: "pure-black-white",
        message: "Pure #000 text on pure #fff. Craft floor REFUSE.",
        fix: "Tinted near-black on tinted near-white from the tokens; contrast stays AA without the glare.",
        detect: pure_black_white,
    },
    Rule {
        id: "design-system-drift",
        message: "Hex color not defined in DESIGN.md tokens.",
        fix: "Use the token (var(--color-*)) or add the color to DESIGN.md via /form-tokens first.",
        detect: design_system_drift,
    },
];

pub struct Finding {
    pub line: usize,
    pub rule: &'static str,
    pub message: String,
    pub fix: &'static str,
}

fn is_disabled_inline(lines: &[&[u16]], line: usize, rule: &str) -> bool {
    let prev: &[u16] = if line >= 2 { lines.get(line - 2).copied().unwrap_or(&[]) } else { &[] };
    let Some(m) = rx(r"design-lint-disable-next-line\s+([^\n]*?)(?:\*\/|-->|\}\}|$)", false).exec(prev, 0) else { return false };
    let ids = cap(prev, &m, 1).unwrap_or(&[]);
    ids.split(|&c| is_js_space(c) || c == b',' as u16).filter(|s| !s.is_empty()).any(|id| {
        let id = string_of(id);
        id == rule || id == "all"
    })
}

/// lintSource with tier "immediate". `ext` is the lower-cased extension with dot.
pub fn lint_source(file: &str, src: &[u16], ext: &str, design_md: Option<DesignMd>, ignored: &HashSet<String>, started: Instant, budget_ms: u128) -> Vec<Finding> {
    if !matches!(ext, ".tsx" | ".jsx" | ".vue" | ".svelte" | ".html" | ".css" | ".scss") {
        return vec![];
    }
    let mut ctx = build_context(file, src, ext);
    ctx.design_md = design_md;
    let src_lines: Vec<&[u16]> = src.split(|&c| c == 10).collect();
    let mut findings: Vec<Finding> = vec![];
    let mut seen: HashSet<String> = HashSet::new();
    for rule in &RULES {
        if started.elapsed().as_millis() > budget_ms {
            break;
        }
        if ignored.contains(rule.id) {
            continue;
        }
        let Ok(hits) = (rule.detect)(&ctx) else { continue };
        for h in hits {
            let key = format!("{}:{}", rule.id, h.line);
            if !seen.insert(key) {
                continue;
            }
            if is_disabled_inline(&src_lines, h.line, rule.id) {
                continue;
            }
            let message = h.message.filter(|m| !m.is_empty()).unwrap_or_else(|| rule.message.to_string());
            findings.push(Finding { line: h.line, rule: rule.id, message, fix: rule.fix });
        }
    }
    findings.sort_by(|a, b| a.line.cmp(&b.line).then(a.rule.cmp(b.rule)));
    findings
}

/// loadDesignMd: only the `hex` token set matters to the immediate rules.
pub fn load_design_md(root: &std::path::Path) -> Option<DesignMd> {
    let f = root.join("DESIGN.md");
    if std::fs::metadata(&f).ok()?.len() > 512 * 1024 {
        return None;
    }
    let text = u16s(&String::from_utf8_lossy(&std::fs::read(&f).ok()?));
    let mut hex = HashSet::new();
    for m in rx(r"#([0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b", false).match_all(&text) {
        let mut h = string_of(cap(&text, &m, 1).unwrap_or(&[])).to_lowercase();
        if h.len() <= 4 {
            h = h.chars().flat_map(|c| [c, c]).collect();
        }
        hex.insert(h[..6].to_string());
    }
    for m in rx(r"\b(?:rgba?|hsla?)\([^)]{5,60}\)", true).match_all(&text) {
        if let Ok(Some(c)) = parse_color(&string_of(cap(&text, &m, 0).unwrap_or(&[]))) {
            let h = |v: f64| {
                let v = 0f64.max(255f64.min(v));
                if v.is_nan() { "NaN".to_string() } else { format!("{:02x}", v as i64) }
            };
            hex.insert(format!("{}{}{}", h(c.r), h(c.g), h(c.b)));
        }
    }
    Some(DesignMd { hex })
}
