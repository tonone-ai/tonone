//! Port of team/form/hooks/form-design-lint.js (PostToolUse Edit/MultiEdit/Write).
//! Opt-in advisory design linter for the file just edited; never blocks. The lint
//! engine (tier "immediate" rules) lives in `lint`.

mod lint;

use super::warden_guard::jsre::{Regex, js_to_string, js_trim, js_truthy, string_of, u16s};
use serde_json::Value;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const BUDGET_MS: u128 = 1200;
const MAX_FILE_BYTES: u64 = 300 * 1024;
const MAX_SHOWN: usize = 5;
const MAX_STATE: usize = 400;
const MAX_STDIN: usize = 4 * 1024 * 1024;
const STACK: usize = 256 * 1024 * 1024;

// ── env / paths (Node `os` and posix `path` semantics) ───────────────────────

fn env_state() -> &'static str {
    let v = js_trim(&std::env::var_os("TONONE_DESIGN_LINT").map(|v| v.to_string_lossy().into_owned()).unwrap_or_default()).to_lowercase();
    match v.as_str() {
        "off" | "0" | "false" | "no" => "off",
        "on" | "1" | "true" | "yes" => "on",
        _ => "",
    }
}

/// `os.tmpdir()`: TMPDIR, TMP, TEMP (first non-empty), else /tmp; trailing slash dropped.
pub(super) fn tmpdir() -> String {
    let mut p = ["TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(|k| std::env::var_os(k).map(|v| v.to_string_lossy().into_owned()).filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "/tmp".into());
    if p.len() > 1 && p.ends_with('/') {
        p.pop();
    }
    p
}

fn normalize_segments(path: &str, absolute: bool) -> String {
    let mut out: Vec<&str> = vec![];
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|l| *l != "..") {
                    out.pop();
                } else if !absolute {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

/// `path.resolve(a, b)` for two non-empty args.
fn resolve(a: &str, b: &str) -> String {
    let mut joined = if b.starts_with('/') {
        b.to_string()
    } else if a.starts_with('/') {
        format!("{a}/{b}")
    } else {
        let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        format!("{cwd}/{a}/{b}")
    };
    if !joined.starts_with('/') {
        joined = format!("{}/{joined}", std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    }
    let n = normalize_segments(&joined, true);
    format!("/{n}")
}

fn dirname(p: &str) -> String {
    match p.rfind('/') {
        None => ".".into(),
        Some(0) => "/".into(),
        Some(i) => p[..i].to_string(),
    }
}

fn extname(p: &str) -> String {
    let base = p.trim_end_matches('/');
    let base = base.rsplit('/').next().unwrap_or(base);
    match base.rfind('.') {
        Some(i) if i > 0 && base != ".." => base[i..].to_string(),
        _ => String::new(),
    }
}

fn relative(from: &str, to: &str) -> String {
    if from == to {
        return String::new();
    }
    let f: Vec<&str> = from.split('/').filter(|s| !s.is_empty()).collect();
    let t: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let common = f.iter().zip(&t).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; f.len() - common];
    parts.extend(&t[common..]);
    parts.join("/")
}

// ── sha1 (state-file dedup keys must match JS exactly) ───────────────────────

fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

fn hash12(s: &str) -> String {
    sha1_hex(s.as_bytes())[..12].to_string()
}

// ── root / config ────────────────────────────────────────────────────────────

fn find_root(start: &str) -> String {
    let mut dir = resolve("/", start);
    for _ in 0..20 {
        let d = Path::new(&dir);
        if d.join(".tonone").join("design.json").exists() || d.join("DESIGN.md").exists() || d.join(".git").exists() {
            return dir;
        }
        let up = dirname(&dir);
        if up == dir {
            break;
        }
        dir = up;
    }
    resolve("/", start)
}

struct Config {
    hook: bool,
    ignore_rules: HashSet<String>,
    ignore_files: Vec<Regex>,
}

fn glob_to_regex(glob: &str) -> Option<Regex> {
    let g = glob.replace('\\', "/");
    let g = g.strip_prefix("./").unwrap_or(&g);
    let c: Vec<char> = g.chars().collect();
    let mut re = String::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '*' => {
                if c.get(i + 1) == Some(&'*') {
                    i += 1;
                    if c.get(i + 1) == Some(&'/') {
                        i += 1;
                        re.push_str("(?:.*/)?");
                    } else {
                        re.push_str(".*");
                    }
                } else {
                    re.push_str("[^/]*");
                }
            }
            '?' => re.push_str("[^/]"),
            ch => {
                if ".+^${}()|[]\\".contains(ch) {
                    re.push('\\');
                }
                re.push(ch);
            }
        }
        i += 1;
    }
    Regex::new(&format!("^{re}$"), false).ok()
}

fn load_config(root: &str) -> Config {
    let mut cfg = Config { hook: false, ignore_rules: HashSet::new(), ignore_files: vec![] };
    let Ok(bytes) = std::fs::read(Path::new(root).join(".tonone").join("design.json")) else { return cfg };
    let Ok(j) = serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes)) else { return cfg };
    let Some(obj) = j.as_object() else { return cfg }; // arrays are objects in JS but carry none of these keys
    cfg.hook = obj.get("hook") == Some(&Value::Bool(true));
    let names = |key: &str, field: &str| -> Vec<String> {
        let Some(Value::Array(a)) = obj.get(key) else { return vec![] };
        a.iter()
            .filter_map(|e| match e {
                Value::String(s) => Some(s.clone()),
                Value::Object(o) => o.get(field).and_then(|v| v.as_str()).map(str::to_string),
                _ => None,
            })
            .collect()
    };
    cfg.ignore_rules = names("ignoreRules", "rule").into_iter().collect();
    cfg.ignore_files = names("ignoreFiles", "glob").iter().filter_map(|g| glob_to_regex(g)).collect();
    cfg
}

// ── state / metrics ──────────────────────────────────────────────────────────

fn state_path(session: Option<&Value>) -> PathBuf {
    let raw = match session {
        Some(v) if js_truthy(v) => js_to_string(v),
        _ => "nosession".to_string(),
    };
    // /[^\w.-]/g over UTF-16 units: an astral char becomes two underscores.
    let safe: String = raw.encode_utf16().map(|c| if c < 128 && ((c as u8).is_ascii_alphanumeric() || c == b'_' as u16 || c == b'.' as u16 || c == b'-' as u16) { c as u8 as char } else { '_' }).take(80).collect();
    PathBuf::from(tmpdir()).join(format!("tonone-design-lint-{safe}.json"))
}

fn load_seen(p: &Path) -> Vec<Value> {
    let Ok(b) = std::fs::read(p) else { return vec![] };
    match serde_json::from_str::<Value>(&String::from_utf8_lossy(&b)) {
        Ok(Value::Object(o)) => match o.get("seen") {
            Some(Value::Array(a)) => a.clone(),
            _ => vec![],
        },
        _ => vec![],
    }
}

fn save_seen(p: &Path, seen: &[Value]) {
    let tail = &seen[seen.len().saturating_sub(MAX_STATE)..];
    let _ = std::fs::write(p, format!("{{\"v\":1,\"seen\":{}}}", serde_json::to_string(tail).unwrap_or_default()));
}

fn iso_now() -> String {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
}

fn metric(input: &Value, root: &str, fresh: &[lint::Finding]) {
    if std::env::var("TONONE_METRICS").ok().as_deref() != Some("on") {
        return;
    }
    let base: PathBuf = match std::env::var_os("CLAUDE_PROJECT_DIR").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => match input.get("cwd") {
            Some(Value::String(s)) if !s.is_empty() => PathBuf::from(s),
            Some(v) if js_truthy(v) => return, // path.join throws on non-strings
            _ => PathBuf::from(root),
        },
    };
    let dir = base.join(".tonone");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let mut rules: Vec<&str> = vec![];
    for f in fresh {
        if !rules.contains(&f.rule) {
            rules.push(f.rule);
        }
    }
    rules.truncate(10);
    let line = format!(
        "{{\"ts\":\"{}\",\"tool\":\"form-lint\",\"event\":\"hook_shown\",\"shown\":{},\"total\":{},\"rules\":{}}}\n",
        iso_now(),
        fresh.len().min(MAX_SHOWN),
        fresh.len(),
        serde_json::to_string(&rules).unwrap_or_default()
    );
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(dir.join("metrics.jsonl")) {
        let _ = f.write_all(line.as_bytes());
    }
}

// ── evaluate ─────────────────────────────────────────────────────────────────

fn evaluate(input: &Value) -> Option<String> {
    let started = Instant::now();
    let obj = input.as_object()?;
    if !matches!(obj.get("tool_name").and_then(|t| t.as_str()), Some("Edit" | "MultiEdit" | "Write")) {
        return None;
    }
    let env = env_state();
    if env == "off" {
        return None;
    }
    let fp = obj.get("tool_input").and_then(|t| t.as_object()).and_then(|t| t.get("file_path")).and_then(|f| f.as_str()).filter(|f| !f.is_empty())?;
    // path.resolve(cwd, fp) walks right to left and stops at the first absolute path,
    // so cwd is only type-checked (TypeError) when fp is relative.
    let cwd = if fp.starts_with('/') {
        String::new()
    } else {
        match obj.get("cwd") {
            Some(v) if js_truthy(v) => v.as_str()?.to_string(),
            _ => std::env::current_dir().ok()?.to_string_lossy().into_owned(),
        }
    };
    let abs = resolve(&cwd, fp);
    let ext = extname(&abs).to_lowercase();
    if !matches!(ext.as_str(), ".tsx" | ".jsx" | ".vue" | ".svelte" | ".html" | ".css" | ".scss") {
        return None;
    }
    let root = find_root(&dirname(&abs));
    let config = load_config(&root);
    if env != "on" && !config.hook {
        return None;
    }
    let rel = relative(&root, &abs);
    if rel.starts_with("..") || config.ignore_files.iter().any(|re| re.test(&u16s(&rel))) {
        return None;
    }
    let md = std::fs::metadata(&abs).ok()?;
    if !md.is_file() || md.len() > MAX_FILE_BYTES {
        return None;
    }
    let src = String::from_utf8_lossy(&std::fs::read(&abs).ok()?).into_owned();
    let src16 = u16s(&src);
    let design = lint::load_design_md(Path::new(&root));
    let findings = lint::lint_source(&rel, &src16, &ext, design, &config.ignore_rules, started, BUDGET_MS);
    if findings.is_empty() {
        return None;
    }
    let lines: Vec<&[u16]> = src16.split(|&c| c == 10).collect();
    let sp = state_path(obj.get("session_id"));
    let mut seen = load_seen(&sp);
    let mut fresh: Vec<lint::Finding> = vec![];
    for f in findings {
        let line = lines.get(f.line.wrapping_sub(1)).map(|l| js_trim(&string_of(l))).unwrap_or_default();
        let h = hash12(&format!("{rel}|{}|{line}", f.rule));
        if seen.iter().any(|s| s.as_str() == Some(h.as_str())) {
            continue;
        }
        seen.push(Value::String(h));
        fresh.push(f);
    }
    if fresh.is_empty() {
        return None;
    }
    save_seen(&sp, &seen);
    metric(input, &root, &fresh);
    let shown: Vec<String> = fresh.iter().take(MAX_SHOWN).map(|f| format!("- {rel}:{} [{}] {} Fix: {}", f.line, f.rule, f.message, f.fix)).collect();
    let more = fresh.len() - shown.len();
    let mut text = vec![format!("design-lint: {} mechanical issue(s) in {rel}", fresh.len())];
    text.extend(shown);
    if more > 0 {
        text.push(format!("{more} more, run /form-lint"));
    }
    text.push("Fix them, or suppress with a reason (design-lint-disable-next-line <rule>). Advisory only; do not stop work.".into());
    Some(text.join("\n"))
}

pub fn run(event: &Value) {
    // JS drops stdin over 4M UTF-16 units; the raw length is gone, so measure the
    // re-serialised event (differs from raw only by JSON whitespace/escapes).
    let raw = serde_json::to_string(event).unwrap_or_default();
    if raw.len() > MAX_STDIN && raw.encode_utf16().count() > MAX_STDIN {
        return;
    }
    let out = std::thread::scope(|s| {
        std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, || evaluate(event)).ok().and_then(|h| h.join().ok())
    });
    if let Some(Some(text)) = out {
        let t = serde_json::to_string(&text).unwrap_or_default();
        crate::event::emit(&format!("{{\"hookSpecificOutput\":{{\"hookEventName\":\"PostToolUse\",\"additionalContext\":{t}}}}}"), 0);
    }
}
