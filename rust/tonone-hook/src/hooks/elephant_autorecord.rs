//! Port of elephant/hooks/elephant-autorecord.js (PreToolUse, Bash).
//! Before a `git commit -m ...` runs: append a memory line to ./ELEPHANT.md and
//! ~/.claude/elephant/memory.md, then `git add -- ELEPHANT.md`. No stdout, exit 0.
//! JS crashes (uncaught I/O errors) exit 1, replicated via `emit("", 1)`.
//! JS quirks are kept on purpose (see tests/parity_elephant_autorecord.rs).
//!
//! This module also hosts the small JS-semantics helpers shared with the other
//! two elephant hooks (`pub(super)`): JS `\s`/trim, truthiness, String(), Number->string.

use crate::event::emit;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LOCAL_HEADER: &str = "---\n> Team memory managed by [🐘 elephant](https://github.com/tonone-ai/elephant) — commit this file with your changes. Shared across sessions, repos, and teammates.\n---\n";
const GLOBAL_HEADER: &str = "---\n> Memory managed by [🐘 elephant](https://github.com/tonone-ai/elephant) — cross-session, cross-repo, cross-team memory for Claude Code.\n---\n";

// ---------------------------------------------------------------- JS helpers

/// JS `\s` / `String.prototype.trim` whitespace set (differs from char::is_whitespace).
pub(super) fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{b}'
            | '\u{c}'
            | '\r'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

pub(super) fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// JS `\w` (ASCII only), as used by `\b`.
pub(super) fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

pub(super) fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// ECMAScript Number::toString for a finite f64.
pub(super) fn js_num(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-Infinity" } else { "Infinity" }.into();
    }
    let (neg, x) = (x < 0.0, x.abs());
    let sci = format!("{x:e}");
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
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
        let e = n - 1;
        let sign = if e >= 0 { '+' } else { '-' };
        if k == 1 {
            format!("{digits}e{sign}{}", e.abs())
        } else {
            format!("{}.{}e{sign}{}", &digits[..1], &digits[1..], e.abs())
        }
    };
    if neg { format!("-{body}") } else { body }
}

/// JS `String(value)` for a JSON-derived value.
pub(super) fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => js_num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|e| if e.is_null() { String::new() } else { js_string(e) })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// `data.tool_input?.command || (data.input && data.input.command) || ""`
/// as `Some(truthy value)` / `None` (for the empty-string fallback).
pub(super) fn command_value(event: &Value) -> Option<&Value> {
    if let Some(c) = event.get("tool_input").and_then(|t| t.get("command"))
        && js_truthy(c)
    {
        return Some(c);
    }
    let input = event.get("input")?;
    if !js_truthy(input) {
        return None;
    }
    let c = input.get("command")?;
    js_truthy(c).then_some(c)
}

// ------------------------------------------------------------ message filters

/// Case-insensitive (ASCII, like JS /i for these ASCII patterns) prefix strip.
fn ci_prefix<'a>(s: &'a str, lit: &str) -> Option<&'a str> {
    let mut it = s.char_indices();
    for l in lit.chars() {
        let (_, c) = it.next()?;
        if !c.eq_ignore_ascii_case(&l) {
            return None;
        }
    }
    Some(it.next().map_or("", |(i, _)| &s[i..]))
}

fn digits1(s: &str) -> Option<&str> {
    let r = s.trim_start_matches(|c: char| c.is_ascii_digit());
    (r.len() < s.len()).then_some(r)
}

/// `\d+\.\d+\.\d+`
fn semver_like(s: &str) -> bool {
    digits1(s)
        .and_then(|r| r.strip_prefix('.'))
        .and_then(digits1)
        .and_then(|r| r.strip_prefix('.'))
        .and_then(digits1)
        .is_some()
}

fn strip_opt_v(s: &str) -> &str {
    s.strip_prefix(['v', 'V']).unwrap_or(s)
}

fn is_noise(s: &str) -> bool {
    if ci_prefix(s, "merge pull request #").and_then(digits1).is_some()
        || ci_prefix(s, "merge branch ").is_some()
        || ci_prefix(s, "merge remote-tracking branch ").is_some()
    {
        return true;
    }
    if let Some(r) = ci_prefix(s, "chore:") {
        let r = r.trim_start_matches(js_space);
        if let Some(r) = ci_prefix(r, "bump ") {
            if ci_prefix(r, "version").is_some() {
                return true;
            }
            if let Some(r2) = ci_prefix(r, "to ")
                && strip_opt_v(r2).starts_with(|c: char| c.is_ascii_digit())
            {
                return true;
            }
        }
        if ci_prefix(r, "release ").is_some()
            || ci_prefix(r, "sync ELEPHANT autorecord entry").is_some()
            || ci_prefix(r, "autorecord memory sync").is_some()
        {
            return true;
        }
    }
    if let Some(r) = s.strip_prefix('v')
        && semver_like(r)
    {
        return true;
    }
    if let Some(r) = ci_prefix(s, "release") {
        let t = r.trim_start_matches(js_space);
        if t.len() < r.len() && semver_like(strip_opt_v(t)) {
            return true;
        }
    }
    false
}

fn is_important(s: &str) -> bool {
    for w in ["breaking", "revert", "release", "deploy"] {
        if let Some(r) = ci_prefix(s, w)
            && r.starts_with(|c: char| js_space(c) || matches!(c, '!' | ':' | '('))
        {
            return true;
        }
    }
    for w in ["feat!:", "fix!:"] {
        if ci_prefix(s, w).is_some() {
            return true;
        }
    }
    s.to_ascii_lowercase().contains("breaking change")
}

/// Returns (text, text_has_lone_surrogate). JS slices 100 UTF-16 units, which can
/// leave a lone high surrogate; it is written as U+FFFD but never equals file text.
fn caveman(text: &str) -> (String, bool) {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if is_word(c[i]) && (i == 0 || !is_word(c[i - 1])) {
            let mut j = i;
            while j < c.len() && is_word(c[j]) {
                j += 1;
            }
            let w: String = c[i..j].iter().collect::<String>().to_ascii_lowercase();
            if matches!(
                w.as_str(),
                "a" | "an" | "the" | "just" | "really" | "basically" | "actually" | "simply"
            ) {
                out.push(' ');
                while j < c.len() && js_space(c[j]) {
                    j += 1;
                }
            } else {
                out.extend(&c[i..j]);
            }
            i = j;
            continue;
        }
        out.push(c[i]);
        i += 1;
    }
    let mut collapsed = String::new();
    let mut in_ws = false;
    for ch in out.chars() {
        if js_space(ch) {
            if !in_ws {
                collapsed.push(' ');
            }
            in_ws = true;
        } else {
            collapsed.push(ch);
            in_ws = false;
        }
    }
    let mut units: Vec<u16> = js_trim(&collapsed).encode_utf16().collect();
    units.truncate(100);
    let lone = units.last().is_some_and(|u| (0xD800..0xDC00).contains(u));
    (String::from_utf16_lossy(&units), lone)
}

// ------------------------------------------------------------ command parsing

const KNOWN_VALUE_FLAGS: &[&str] = &[
    "-m", "--message", "-F", "--file", "-c", "--reedit-message", "-C", "--reuse-message",
    "--fixup", "--squash", "--author", "--date", "-t", "--template", "-S", "--gpg-sign",
    "--cleanup",
];

/// `/\s--\s+\S/.test(args)`
fn has_dashdash_path(a: &[char]) -> bool {
    for i in 0..a.len() {
        if js_space(a[i]) && a.get(i + 1) == Some(&'-') && a.get(i + 2) == Some(&'-') {
            let mut k = i + 3;
            if !a.get(k).is_some_and(|c| js_space(*c)) {
                continue;
            }
            while k < a.len() && js_space(a[k]) {
                k += 1;
            }
            if k < a.len() {
                return true;
            }
        }
    }
    false
}

/// `args.match(/"([^"]*)"|'([^']*)'|\S+/g)`
fn tokens(a: &[char]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < a.len() {
        let ch = a[i];
        if (ch == '"' || ch == '\'')
            && let Some(rel) = a[i + 1..].iter().position(|&x| x == ch)
        {
            out.push(a[i..i + rel + 2].iter().collect());
            i += rel + 2;
            continue;
        }
        if !js_space(ch) {
            let st = i;
            while i < a.len() && !js_space(a[i]) {
                i += 1;
            }
            out.push(a[st..i].iter().collect());
            continue;
        }
        i += 1;
    }
    out
}

fn has_explicit_pathspec(cmd: &str) -> bool {
    let c: Vec<char> = cmd.chars().collect();
    // /\bgit\s+commit\b(.*?)(?:&&|;|\||$)/s : first match, lazy group ends at the first terminator
    let mut args_start = None;
    'outer: for p in 0..c.len() {
        if c[p] != 'g' || c.get(p + 1) != Some(&'i') || c.get(p + 2) != Some(&'t') {
            continue;
        }
        if p > 0 && is_word(c[p - 1]) {
            continue;
        }
        let mut i = p + 3;
        let st = i;
        while i < c.len() && js_space(c[i]) {
            i += 1;
        }
        if i == st {
            continue;
        }
        for (n, w) in "commit".chars().enumerate() {
            if c.get(i + n) != Some(&w) {
                continue 'outer;
            }
        }
        i += 6;
        if c.get(i).is_some_and(|x| is_word(*x)) {
            continue;
        }
        args_start = Some(i);
        break;
    }
    let Some(s) = args_start else { return false };
    let mut e = s;
    while e < c.len() {
        if c[e] == ';' || c[e] == '|' || (c[e] == '&' && c.get(e + 1) == Some(&'&')) {
            break;
        }
        e += 1;
    }
    let args = &c[s..e];
    if has_dashdash_path(args) {
        return true;
    }
    let mut expect_value = false;
    for tok in tokens(args) {
        if expect_value {
            expect_value = false;
            continue;
        }
        if tok.starts_with('-') {
            let flag = tok.split('=').next().unwrap_or("");
            if KNOWN_VALUE_FLAGS.contains(&flag) && !tok.contains('=') {
                expect_value = true;
            }
            continue;
        }
        return true;
    }
    false
}

/// Some("") is possible and means "matched but empty" (JS returns "" too).
fn extract_commit_msg(cmd: &str) -> Option<String> {
    // /git commit -m[^<]*<<'?EOF'?\n(.*?)(?:\n\nCo-Authored|\nCo-Authored|\nEOF)/s
    for (s, _) in cmd.match_indices("git commit -m") {
        let rest = &cmd[s + 13..];
        let Some(k) = rest.find('<') else { continue };
        let Some(r) = rest[k..].strip_prefix("<<") else { continue };
        let r = r.strip_prefix('\'').unwrap_or(r);
        let Some(r) = r.strip_prefix("EOF") else { continue };
        let r = r.strip_prefix('\'').unwrap_or(r);
        let Some(r) = r.strip_prefix('\n') else { continue };
        for (j, _) in r.match_indices('\n') {
            let t = &r[j..];
            if t.starts_with("\n\nCo-Authored")
                || t.starts_with("\nCo-Authored")
                || t.starts_with("\nEOF")
            {
                let first = js_trim(&r[..j]).split('\n').next().unwrap_or("");
                return Some(js_trim(first).to_string());
            }
        }
    }
    // /git commit -m ["']([^"'\n]+)["']/  (closing quote may be either kind)
    for (s, _) in cmd.match_indices("git commit -m ") {
        let rest = &cmd[s + 14..];
        let Some(r) = rest.strip_prefix(['"', '\'']) else { continue };
        let run = r.find(['"', '\'', '\n']).unwrap_or(r.len());
        if run > 0 && r[run..].starts_with(['"', '\'']) {
            return Some(js_trim(&r[..run]).to_string());
        }
    }
    None
}

// ------------------------------------------------------------------ memory io

fn timestamp() -> String {
    // local time like JS `new Date()`; no tz crate, so ask date(1)
    if let Ok(o) = Command::new("date")
        .arg("+%Y-%m-%d %H:%M")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    {
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if o.status.success() && s.len() == 16 {
            return s;
        }
    }
    // shortcut: date(1) missing -> UTC instead of local time; upgrade if that ever happens in the wild
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rem / 3600, rem % 3600 / 60)
}

fn git_config(key: &str) -> Option<String> {
    let o = Command::new("git")
        .args(["config", key])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| js_trim(&String::from_utf8_lossy(&o.stdout)).to_string())
}

fn author() -> String {
    if let Some(e) = git_config("user.email").filter(|e| !e.is_empty()) {
        return e.split('@').next().unwrap_or("").to_string();
    }
    if let Some(n) = git_config("user.name").filter(|n| !n.is_empty()) {
        return n.split(js_space).next().unwrap_or("").to_lowercase();
    }
    std::env::var("USER").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| "unknown".into())
}

fn is_author_char(c: char) -> bool {
    is_word(c) || c == '.' || c == '-'
}

/// `.replace(/\s*—\s*@[\w.-]+\s*$/, "")`
fn strip_author(s: &str) -> &str {
    let t = s.trim_end_matches(js_space);
    let mut idx = t.len();
    for (i, c) in t.char_indices().rev() {
        if !is_author_char(c) {
            break;
        }
        idx = i;
    }
    if idx == t.len() {
        return s;
    }
    let Some(before) = t[..idx].strip_suffix('@') else { return s };
    let Some(before) = before.trim_end_matches(js_space).strip_suffix('—') else { return s };
    &s[..before.trim_end_matches(js_space).len()]
}

fn normalize_line(l: &str) -> String {
    let mut l = l;
    if let Some(r) = l.strip_prefix("[!!]") {
        l = r.trim_start_matches(js_space);
    }
    // /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}\s*:\s*/
    let b = l.as_bytes();
    if b.len() >= 16
        && b[..16].iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 => *c == b':',
            _ => c.is_ascii_digit(),
        })
        && let Some(r) = l[16..].trim_start_matches(js_space).strip_prefix(':')
    {
        l = r.trim_start_matches(js_space);
    }
    js_trim(strip_author(l)).to_string()
}

fn read_existing_texts(path: &Path) -> HashSet<String> {
    match fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b)
            .split('\n')
            .filter(|l| !l.is_empty())
            .map(normalize_line)
            .collect(),
        Err(_) => HashSet::new(),
    }
}

fn acquire_lock(lock: &Path) -> bool {
    for _ in 0..20 {
        match OpenOptions::new().write(true).create_new(true).open(lock) {
            Ok(_) => return true,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = fs::metadata(lock)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| SystemTime::now().duration_since(t).ok())
                    .is_some_and(|d| d.as_secs_f64() * 1000.0 > 5000.0);
                if stale && fs::remove_file(lock).is_ok() {
                    continue;
                }
                let jitter = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| u64::from(d.subsec_nanos()) / 1000 % 100);
                std::thread::sleep(Duration::from_millis(50 + jitter));
            }
            Err(_) => return false,
        }
    }
    false
}

/// One header block: `\n*---\n(?:>[^\n]*\n)+---\n*` (closing fence needs no newline), returns end offset.
fn match_header(b: &[u8], i: usize) -> Option<usize> {
    let mut n = i;
    while b.get(n) == Some(&b'\n') {
        n += 1;
    }
    if !b[n..].starts_with(b"---\n") {
        return None;
    }
    n += 4;
    let mut count = 0;
    while b.get(n) == Some(&b'>') {
        let p = b[n..].iter().position(|&c| c == b'\n')?;
        n += p + 1;
        count += 1;
    }
    if count == 0 || !b[n..].starts_with(b"---") {
        return None;
    }
    n += 3;
    while b.get(n) == Some(&b'\n') {
        n += 1;
    }
    Some(n)
}

fn strip_headers(content: &str) -> String {
    let b = content.as_bytes();
    let (mut out, mut i, mut from) = (String::new(), 0, 0);
    while i < b.len() {
        if let Some(end) = match_header(b, i) {
            out.push_str(&content[from..i]);
            out.push('\n');
            i = end;
            from = end;
        } else {
            i += 1;
        }
    }
    out.push_str(&content[from..]);
    out
}

fn append_lines(path: &Path, lines: &[String], header: &str) -> std::io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    let mut lock_name = path.as_os_str().to_owned();
    lock_name.push(".lock");
    let lock = PathBuf::from(lock_name);
    let locked = acquire_lock(&lock);
    let joined = lines.join("\n");
    let res = (|| -> std::io::Result<()> {
        if !path.exists() {
            return fs::write(path, format!("{header}\n{joined}\n"));
        }
        let content = String::from_utf8_lossy(&fs::read(path)?).into_owned();
        if !content.starts_with(header) {
            let existing = strip_headers(&content);
            let body = existing.trim_start_matches('\n').trim_end_matches(js_space);
            let body = if body.is_empty() { String::new() } else { format!("{body}\n") };
            return fs::write(path, format!("{header}\n{body}{joined}\n"));
        }
        let mut prefix = "";
        if let Ok(mut f) = fs::File::open(path)
            && let Ok(size) = f.metadata().map(|m| m.len())
        {
            let mut last = [0u8; 1];
            if size > 0
                && f.seek(SeekFrom::Start(size - 1)).is_ok()
                && f.read_exact(&mut last).is_ok()
                && last[0] != b'\n'
            {
                prefix = "\n";
            }
        }
        OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?
            .write_all(format!("{prefix}{joined}\n").as_bytes())
    })();
    if locked {
        let _ = fs::remove_file(&lock);
    }
    res
}

fn home_dir() -> PathBuf {
    // libuv: HOME wins even when empty; passwd lookup only when unset
    match std::env::var_os("HOME") {
        Some(h) => PathBuf::from(h),
        None => std::env::home_dir().unwrap_or_default(),
    }
}

pub fn run(event: &Value) {
    let Some(cmd_v) = command_value(event) else { return };
    let Some(cmd) = cmd_v.as_str() else {
        // JS: cmd.match is not a function -> uncaught TypeError (exit 1), but only
        // when raw stdin contains "git commit" (otherwise the fast exit wins).
        if event.to_string().contains("git commit") {
            emit("", 1);
        }
        return;
    };
    if has_explicit_pathspec(cmd) {
        return;
    }
    let Some(msg) = extract_commit_msg(cmd) else { return };
    if msg.is_empty() || is_noise(&msg) {
        return;
    }
    let (text, lone) = caveman(&msg);
    let important = is_important(&msg);

    let Ok(cwd) = std::env::current_dir() else { emit("", 1) };
    let local = cwd.join("ELEPHANT.md");
    let legacy = cwd.join(".elephant").join("memory.md");
    let global = home_dir().join(".claude").join("elephant").join("memory.md");
    let repo = cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    if legacy.exists() && !local.exists() && fs::rename(&legacy, &local).is_ok() {
        let _ = fs::remove_dir(cwd.join(".elephant"));
    }

    let ts = timestamp();
    let author = author();
    let existing_local = read_existing_texts(&local);
    let existing_global = read_existing_texts(&global);

    let have_local = !lone && existing_local.contains(&text);
    let have_global =
        !lone && (existing_global.contains(&format!("{repo} : {text}")) || existing_global.contains(&text));
    let mark = if important { "[!!] " } else { "" };
    let new_local: Vec<String> = if have_local {
        vec![]
    } else {
        vec![format!("{mark}{ts} : {text} — @{author}")]
    };
    let new_global: Vec<String> = if have_global {
        vec![]
    } else {
        vec![format!("{mark}{ts} : {repo} : {text} — @{author}")]
    };

    if append_lines(&local, &new_local, LOCAL_HEADER).is_err()
        || append_lines(&global, &new_global, GLOBAL_HEADER).is_err()
    {
        emit("", 1); // JS: uncaught fs error after the lock `finally`
    }
    if !new_local.is_empty() {
        let _ = Command::new("git")
            .args(["add", "--", "ELEPHANT.md"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_num_matches_ecmascript() {
        for (x, s) in [
            (1.0, "1"),
            (1.1, "1.1"),
            (-0.0, "0"),
            (1e21, "1e+21"),
            (1e-7, "1e-7"),
            (123456789012345680000.0, "123456789012345680000"),
            (0.000001, "0.000001"),
            (1.5e300, "1.5e+300"),
        ] {
            assert_eq!(js_num(x), s);
        }
    }

    #[test]
    fn author_suffix() {
        assert_eq!(normalize_line("[!!] 2026-01-02 03:04 : x y — @bob"), "x y");
        assert_eq!(normalize_line("a — @x — @y"), "a — @x");
        assert_eq!(normalize_line("a — @x z"), "a — @x z");
    }

    #[test]
    fn headers_stripped() {
        let t = format!("{LOCAL_HEADER}\nbody\n");
        assert_eq!(strip_headers(&t).trim_start_matches('\n'), "body\n");
    }
}
