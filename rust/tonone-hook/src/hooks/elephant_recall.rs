//! Port of elephant/hooks/elephant-recall.js (SessionStart).
//! Reads ./ELEPHANT.md and ~/.claude/elephant/memory.md, prints one JSON line with the
//! recalled memory. Never reads stdin. Migrates legacy memory locations when ELEPHANT.md
//! is missing. A JS crash (uncaught error) is exit 1 with no stdout; replicated with `emit("", 1)`.
//!
//! This module also hosts JS-semantics helpers reused by the other three T3 modules
//! (`pub(super)`): JS `\s`/trim, truthiness, String(), Number->string, local time via libc.
//!
//! shortcut: UTC offsets come from libc localtime_r, V8 uses ICU; they agree for current tzdata but
//! may differ for historic (pre-1900 LMT) offsets. Upgrade if a real memory file needs it.

use crate::event::emit;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// JSON.stringify of one string.
pub(super) fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

// ------------------------------------------------------------------ local time

#[repr(C)]
struct Tm {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
    tm_gmtoff: i64,
    tm_zone: *const u8,
}

impl Tm {
    fn zero() -> Tm {
        Tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null(),
        }
    }
}

unsafe extern "C" {
    fn tzset();
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
}

pub(super) struct Wall {
    pub y: i32,
    pub mo: i32,
    pub d: i32,
    pub h: i32,
    pub mi: i32,
}

/// Local wall-clock fields for an epoch second (JS `new Date(ms).getFullYear()` etc.).
pub(super) fn local_wall(epoch_secs: i64) -> Option<Wall> {
    let mut tm = Tm::zero();
    // SAFETY: tm is a valid, correctly laid out struct tm; localtime_r fills it.
    let ok = unsafe {
        tzset();
        !localtime_r(&epoch_secs, &mut tm).is_null()
    };
    ok.then_some(Wall {
        y: tm.tm_year + 1900,
        mo: tm.tm_mon + 1,
        d: tm.tm_mday,
        h: tm.tm_hour,
        mi: tm.tm_min,
    })
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// "YYYY-MM-DD HH:MM" in local time for `now`, like the JS `ts` template.
pub(super) fn local_stamp_now() -> String {
    let w = local_wall(now_ms().div_euclid(1000)).unwrap_or(Wall { y: 1970, mo: 1, d: 1, h: 0, mi: 0 });
    format!("{}-{:02}-{:02} {:02}:{:02}", w.y, w.mo, w.d, w.h, w.mi)
}

/// UTC offset (seconds) in effect at epoch second `t` in the local zone.
fn offset_at(t: i64) -> i64 {
    let mut tm = Tm::zero();
    // SAFETY: tm is a valid struct tm; localtime_r fills it.
    let ok = unsafe {
        tzset();
        !localtime_r(&t, &mut tm).is_null()
    };
    if ok { tm.tm_gmtoff } else { 0 }
}

/// Days since 1970-01-01 of a proleptic Gregorian civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Local wall clock -> epoch seconds with ECMAScript rules: a skipped wall time uses the offset
/// from before the transition, a repeated one resolves to the first occurrence. (libc mktime is
/// not used: it fails for years before 1900 on macOS.)
fn local_to_epoch(y: i32, mo: i32, d: i32, h: i32, mi: i32) -> Option<i64> {
    let civil = (days_from_civil(i64::from(y), i64::from(mo), 1) + i64::from(d) - 1) * 86_400 + i64::from(h) * 3600 + i64::from(mi) * 60;
    let (before, after) = (offset_at(civil - 86_400), offset_at(civil + 86_400));
    if before == after {
        return Some(civil - before);
    }
    let (ta, tb) = (civil - before, civil - after);
    let (va, vb) = (offset_at(ta) == before, offset_at(tb) == after);
    Some(match (va, vb) {
        (true, true) => ta.min(tb),
        (true, false) => ta,
        (false, true) => tb,
        (false, false) => ta,
    })
}

fn num(b: &[u8]) -> i32 {
    b.iter().fold(0, |a, c| a * 10 + i32::from(c - b'0'))
}

/// `new Date("YYYY-MM-DD HH:MM").getTime()` (V8 legacy parser, local time), epoch ms; None = Invalid Date.
fn js_local_date(ts: &str) -> Option<f64> {
    let b = ts.as_bytes();
    let (y, mo, d, h, mi) = (num(&b[0..4]), num(&b[5..7]), num(&b[8..10]), num(&b[11..13]), num(&b[14..16]));
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 24 || mi > 59 || (h == 24 && mi != 0) {
        return None;
    }
    let y = if y < 50 {
        2000 + y
    } else if y < 100 {
        1900 + y
    } else {
        y
    };
    local_to_epoch(y, mo, d, h, mi).map(|s| s as f64 * 1000.0)
}

// -------------------------------------------------------------------- parsing

struct Entry {
    important: bool,
    ts: String,
    date: Option<f64>,
    repo: Option<String>,
    text: String,
}

/// `/^(\d{4}-\d{2}-\d{2} \d{2}:\d{2})/`
fn ts_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 16
        && b[..16].iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b' ',
            13 => *c == b':',
            _ => c.is_ascii_digit(),
        })
}

fn is_lt(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `rest.match(/^([^:]+?)\s*:\s*(.+)$/)` -> (group1, group2)
fn split_repo(rest: &str) -> Option<(&str, &str)> {
    let c = rest.find(':')?;
    if c == 0 {
        return None;
    }
    let head = &rest[..c];
    let first_end = head.chars().next().map_or(0, char::len_utf8);
    let q = head.trim_end_matches(js_space).len().max(first_end);
    let g1 = &head[..q];
    let r = &rest[c + 1..];
    let t = r.trim_start_matches(js_space);
    if !t.is_empty() {
        return (!t.chars().any(is_lt)).then_some((g1, t));
    }
    // `\s*` backs off one char so `.+` can match
    let last = r.chars().next_back()?;
    (!is_lt(last)).then(|| (g1, &r[r.len() - last.len_utf8()..]))
}

fn parse_file(path: &Path, is_global: bool) -> Vec<Entry> {
    let Ok(bytes) = fs::read(path) else { return vec![] };
    let content = String::from_utf8_lossy(&bytes);
    let mut out = Vec::new();
    for line in content.split('\n').filter(|l| !l.is_empty()) {
        let important = line.starts_with("[!!]");
        let body = if important { js_trim(&line[4..]) } else { js_trim(line) };
        if !ts_prefix(body) {
            continue; // every caller filters on tsStr
        }
        let ts = body[..16].to_string();
        let after = &body[16..];
        let t = after.trim_start_matches(js_space);
        let rest = match t.strip_prefix(':') {
            Some(r) => r.trim_start_matches(js_space),
            None => after,
        };
        let (mut repo, mut text) = (None, rest.to_string());
        if is_global && let Some((g1, g2)) = split_repo(rest) {
            repo = Some(js_trim(g1).to_string());
            text = js_trim(g2).to_string();
        }
        out.push(Entry { important, date: js_local_date(&ts), ts, repo, text });
    }
    out
}

// ------------------------------------------------------------------ migration

fn home_dir() -> PathBuf {
    // libuv: HOME wins even when empty; passwd lookup only when unset
    match std::env::var_os("HOME") {
        Some(h) => PathBuf::from(h),
        None => std::env::home_dir().unwrap_or_default(),
    }
}

fn count_lines(content: &str) -> usize {
    content.split('\n').filter(|l| !l.is_empty()).count()
}

fn read_lossy(p: &Path) -> Option<String> {
    fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn mtime_ms(m: &fs::Metadata) -> f64 {
    m.mtime() as f64 * 1e3 + m.mtime_nsec() as f64 / 1e6
}

fn migrate(local: &Path, legacy: &Path) -> Option<usize> {
    if local.exists() {
        return None;
    }
    if legacy.exists()
        && let Some(content) = read_lossy(legacy)
        && !js_trim(&content).is_empty()
        && fs::write(local, &content).is_ok()
    {
        if fs::remove_file(legacy).is_ok() {
            let _ = fs::remove_dir(legacy.parent().unwrap_or(Path::new("")));
        }
        return Some(count_lines(&content));
    }

    let base = home_dir().join(".claude").join("plugins").join("cache").join("tonone-ai").join("tonone");
    let mut names: Vec<_> = fs::read_dir(&base).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    names.sort(); // libuv scandir sorts (alphasort)
    let mut cands: Vec<(PathBuf, f64)> = Vec::new();
    for v in names {
        let c = base.join(v).join(".elephant").join("memory.md");
        if let Ok(m) = fs::metadata(&c) {
            cands.push((c, mtime_ms(&m)));
        }
    }
    cands.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let (source, _) = cands.first()?;
    let content = read_lossy(source)?;
    if js_trim(&content).is_empty() || fs::write(local, &content).is_err() {
        return None;
    }
    Some(count_lines(&content))
}

fn out(system_message: &str, ctx: &str) -> ! {
    let s = format!(
        "{{\"systemMessage\":{},\"hookSpecificOutput\":{{\"hookEventName\":\"SessionStart\",\"additionalContext\":{}}}}}\n",
        json_str(system_message),
        json_str(ctx)
    );
    emit(&s, 0)
}

fn line_of(e: &Entry, force_mark: bool) -> String {
    format!("{}{} : {}", if e.important || force_mark { "[!!] " } else { "" }, e.ts, e.text)
}

pub fn run(_event: &Value) {
    let Ok(cwd) = std::env::current_dir() else { emit("", 1) };
    let local_path = cwd.join("ELEPHANT.md");
    let legacy_path = cwd.join(".elephant").join("memory.md");
    let global_path = home_dir().join(".claude").join("elephant").join("memory.md");
    let repo = cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    let migrated = migrate(&local_path, &legacy_path);

    let now = now_ms();
    let w = local_wall(now.div_euclid(1000));
    let today_str = w.map_or(String::new(), |w| format!("{}-{:02}-{:02}", w.y, w.mo, w.d));
    let cutoff7 = now as f64 - 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

    let key = |e: &Entry| e.date.unwrap_or(0.0);
    let by_date_desc = |a: &Entry, b: &Entry| key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal);
    let mut local = parse_file(&local_path, false);
    local.sort_by(by_date_desc);
    let mut global: Vec<Entry> = parse_file(&global_path, true)
        .into_iter()
        .filter(|e| e.repo.as_deref().is_some_and(|r| !r.is_empty() && r != repo))
        .collect();
    global.sort_by(by_date_desc);

    if local.is_empty() && global.is_empty() {
        let msg = "🐘 no memory yet. run /elephant takeover to seed from git history.";
        out(msg, msg);
    }

    let mut lines: Vec<String> = Vec::new();
    let today: Vec<&Entry> = local.iter().filter(|e| e.ts.starts_with(&today_str)).collect();
    let week: Vec<&Entry> = local
        .iter()
        .filter(|e| !e.ts.starts_with(&today_str) && e.date.is_some_and(|d| d >= cutoff7))
        .collect();
    let older: Vec<&Entry> = local.iter().filter(|e| e.date.is_some_and(|d| d < cutoff7) && e.important).collect();

    for e in &today {
        lines.push(line_of(e, false));
    }
    let week_budget = 10usize.saturating_sub(today.len());
    for e in week.iter().take(week_budget) {
        lines.push(line_of(e, false));
    }
    for e in &older {
        lines.push(line_of(e, true));
    }

    let room = 15i64 - lines.len() as i64;
    if !global.is_empty() && room >= 2 {
        lines.push("── other repos ──".to_string());
        for e in global.iter().take((room - 1) as usize) {
            lines.push(format!("{} : {} ({})", e.repo.as_deref().unwrap_or(""), e.text, &e.ts[5..10]));
        }
    }
    lines.truncate(15);

    let total = local.len();
    let imp = local.iter().filter(|e| e.important).count();
    let newest = local.first().map_or("?", |e| &e.ts[..10]);

    let body = lines.iter().map(|l| format!("├ {l}")).collect::<Vec<_>>().join("\n");
    let header = match migrated {
        Some(n) => format!("🐘 memory migrated — {n} entries moved to ELEPHANT.md"),
        None => format!("🐘 memory loaded — {total} entries"),
    };
    let ctx = [header, body, format!("└ {imp} important · latest: {newest}")].join("\n");
    let status = match migrated {
        Some(n) => format!("🐘 migrated {n} entries → ELEPHANT.md"),
        None => format!("🐘 {total} entries loaded ({imp} important · latest: {newest})"),
    };
    out(&status, &ctx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_split_matches_regex() {
        assert_eq!(split_repo("r : t"), Some(("r", "t")));
        assert_eq!(split_repo("a b : t : u"), Some(("a b", "t : u")));
        assert_eq!(split_repo(": t"), None);
        assert_eq!(split_repo("no colon"), None);
        assert_eq!(split_repo("r :"), None);
        assert_eq!(split_repo("r : a\rb"), None);
        assert_eq!(split_repo("  : t"), Some((" ", "t")));
    }

    #[test]
    fn js_date_validation() {
        assert!(js_local_date("2026-02-31 10:00").is_some());
        assert!(js_local_date("2026-02-32 10:00").is_none());
        assert!(js_local_date("2026-01-01 24:01").is_none());
        assert!(js_local_date("2026-01-01 24:00").is_some());
        assert!(js_local_date("2026-13-01 00:00").is_none());
    }
}
