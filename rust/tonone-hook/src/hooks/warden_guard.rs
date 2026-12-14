//! Port of team/warden/hooks/warden-guard.js (PreToolUse Edit/Write/Bash advisory).
//! Never blocks: advisory JSON on stdout, exit 0 on every path.
//! rules.json is read at runtime from the same place JS reads it
//! (`<plugin root>/team/warden/hooks/rules.json`), never embedded, so the two
//! cannot drift. Regexes in it run on the bundled JS-semantics engine in `jsre`.

pub(super) mod jsre;

use jsre::{Regex, js_to_string, js_truthy, u16s};
use serde_json::{Map, Value};
use std::path::PathBuf;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINES: usize = 20000;
const MAX_LINE_CHARS: usize = 2000;
const MAX_FINDINGS: usize = 5;
const MACRO_PASSES: usize = 4;
const STACK: usize = 256 * 1024 * 1024;

fn label(sev: &str) -> &'static str {
    match sev {
        "CRITICAL" => "■ CRITICAL",
        "WARNING" => "▲ WARNING ",
        _ => "● INFO    ",
    }
}
fn rank(sev: &str) -> u8 {
    match sev {
        "CRITICAL" => 0,
        "WARNING" => 1,
        _ => 2,
    }
}
fn is_shell_ext(e: &str) -> bool {
    matches!(e, "sh" | "bash" | "zsh" | "ksh" | "bats")
}

// ── rule loading ─────────────────────────────────────────────────────────────

struct Capture {
    re: Regex,
    group: Option<usize>,
    min_entropy: f64,
    reject: Option<Vec<Regex>>,
}

pub(super) struct Rule {
    id: String,
    title: String,
    severity: &'static str,
    advice: String,
    targets: Vec<String>,
    ext: Option<Vec<String>>,
    needle: Option<Vec<String>>,
    all: Option<Vec<Regex>>,
    any: Option<Vec<Regex>>,
    none: Option<Vec<Regex>>,
    capture: Option<Capture>,
}

fn expand_macros(pattern: &str, macros: &Map<String, Value>) -> String {
    let mut out = pattern.to_string();
    for _ in 0..MACRO_PASSES {
        let b = out.as_bytes();
        let mut next: Vec<u8> = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'{' && b.get(i + 1) == Some(&b'{') {
                let mut j = i + 2;
                while j < b.len() && (b[j].is_ascii_uppercase() || b[j].is_ascii_digit() || b[j] == b'_') {
                    j += 1;
                }
                if j > i + 2 && b.get(j) == Some(&b'}') && b.get(j + 1) == Some(&b'}') {
                    let key = &out[i + 2..j];
                    if let Some(v) = macros.get(key) {
                        next.extend_from_slice(js_to_string(v).as_bytes());
                        i = j + 2;
                        continue;
                    }
                }
            }
            next.push(b[i]);
            i += 1;
        }
        let next = String::from_utf8(next).unwrap_or_default();
        if next == out {
            break;
        }
        out = next;
    }
    out
}

fn compile_one(pattern: &Value, macros: &Map<String, Value>, base_i: bool) -> Result<Regex, ()> {
    let mut source = expand_macros(&js_to_string(pattern), macros);
    let mut icase = base_i;
    if let Some(rest) = source.strip_prefix("(?i)") {
        icase = true;
        source = rest.to_string();
    } else if let Some(rest) = source.strip_prefix("(?-i)") {
        icase = false;
        source = rest.to_string();
    }
    Regex::new(&source, icase)
}

fn compile_list(list: Option<&Value>, macros: &Map<String, Value>, i: bool) -> Result<Option<Vec<Regex>>, ()> {
    match list {
        Some(Value::Array(a)) if !a.is_empty() => a.iter().map(|p| compile_one(p, macros, i)).collect::<Result<Vec<_>, _>>().map(Some),
        _ => Ok(None),
    }
}

fn js_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::Bool(b) => *b as u8 as f64,
        Value::String(s) => {
            let t = jsre::js_trim(s);
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        _ => f64::NAN,
    }
}

fn group_index(v: Option<&Value>) -> Option<usize> {
    match v {
        Some(g) if js_truthy(g) => match g {
            Value::Number(n) => n.as_u64().map(|x| x as usize),
            Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0')) => s.parse().ok(),
            _ => None,
        },
        _ => Some(1),
    }
}

fn strings_of(v: Option<&Value>) -> Option<Vec<String>> {
    v.and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect())
}

fn build_rule(rule: &Value, macros: &Map<String, Value>) -> Result<Option<Rule>, ()> {
    let Some(obj) = rule.as_object() else { return Ok(None) };
    let Some(id) = obj.get("id").filter(|v| js_truthy(v)) else { return Ok(None) };
    let i = obj.get("i").is_some_and(js_truthy);
    let title = match obj.get("title").filter(|v| js_truthy(v)) {
        Some(t) => js_to_string(t),
        None => js_to_string(id),
    };
    let severity = match obj.get("severity").and_then(|v| v.as_str()) {
        Some("CRITICAL") => "CRITICAL",
        Some("INFO") => "INFO",
        _ => "WARNING",
    };
    let advice = obj.get("advice").filter(|v| js_truthy(v)).map(js_to_string).unwrap_or_default();
    let targets = match obj.get("targets") {
        Some(Value::Array(_)) => strings_of(obj.get("targets")).unwrap_or_default(),
        _ => vec!["code".to_string()],
    };
    let ext = strings_of(obj.get("ext"));
    let needle = obj.get("needle").and_then(|v| v.as_array()).map(|a| a.iter().map(|n| js_to_string(n).to_lowercase()).collect());
    let all = compile_list(obj.get("all"), macros, i)?;
    let any = compile_list(obj.get("any"), macros, i)?;
    let none = compile_list(obj.get("none"), macros, i)?;
    let mut capture = None;
    if let Some(cap) = obj.get("capture").and_then(|c| c.as_object())
        && let Some(pat) = cap.get("pattern").filter(|v| js_truthy(v)) {
            let min_entropy = cap.get("minEntropy").map(js_number).filter(|f| f.is_finite() && *f != 0.0).unwrap_or(0.0);
            capture = Some(Capture {
                re: compile_one(pat, macros, i)?,
                group: group_index(cap.get("group")),
                min_entropy,
                reject: compile_list(cap.get("reject"), macros, i)?,
            });
        }
    if all.is_none() && any.is_none() {
        return Ok(None);
    }
    Ok(Some(Rule { id: js_to_string(id), title, severity, advice, targets, ext, needle, all, any, none, capture }))
}

pub(super) fn load_rules(path: &std::path::Path) -> Vec<Rule> {
    let Ok(bytes) = std::fs::read(path) else { return vec![] };
    let Ok(raw) = serde_json::from_str::<Value>(&String::from_utf8_lossy(&bytes)) else { return vec![] };
    let empty = Map::new();
    let macros = raw.get("macros").and_then(|m| m.as_object()).unwrap_or(&empty);
    let Some(rules) = raw.get("rules").and_then(|r| r.as_array()) else { return vec![] };
    rules.iter().filter_map(|r| build_rule(r, macros).ok().flatten()).collect()
}

fn rules_path() -> PathBuf {
    let root = crate::host::plugin_root();
    let rel = ["team", "warden", "hooks", "rules.json"];
    let direct: PathBuf = root.join(rel.iter().collect::<PathBuf>());
    if direct.exists() {
        return direct;
    }
    // CLAUDE_PLUGIN_ROOT unset: root is the binary's dir (<plugin>/bin).
    let up = root.join("..").join(rel.iter().collect::<PathBuf>());
    if up.exists() { up } else { direct }
}

// ── heuristics ───────────────────────────────────────────────────────────────

/// Shannon entropy as JS computes it: keys per code point, but divided by the
/// UTF-16 length, summed in `Object.keys` order (digit keys ascending first).
fn shannon_entropy(s: &[u16]) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut freq: Vec<(u32, usize)> = vec![];
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let cp = if (0xD800..0xDC00).contains(&c) && s.get(i + 1).is_some_and(|d| (0xDC00..0xE000).contains(d)) {
            i += 1;
            0x10000 + (((c as u32) - 0xD800) << 10) + (s[i] as u32 - 0xDC00)
        } else {
            c as u32
        };
        i += 1;
        match freq.iter_mut().find(|(k, _)| *k == cp) {
            Some(e) => e.1 += 1,
            None => freq.push((cp, 1)),
        }
    }
    let mut digits: Vec<(u32, usize)> = freq.iter().copied().filter(|(k, _)| (48..=57).contains(k)).collect();
    digits.sort();
    let rest = freq.iter().copied().filter(|(k, _)| !(48..=57).contains(k));
    let n = s.len() as f64;
    let mut e = 0.0f64;
    for (_, c) in digits.into_iter().chain(rest) {
        let p = c as f64 / n;
        e -= p * p.log2();
    }
    e
}

fn rule_matches_line(rule: &Rule, line: &[u16]) -> bool {
    if let Some(all) = &rule.all
        && !all.iter().all(|re| re.test(line)) {
            return false;
        }
    if let Some(any) = &rule.any
        && !any.iter().any(|re| re.test(line)) {
            return false;
        }
    if let Some(none) = &rule.none
        && none.iter().any(|re| re.test(line)) {
            return false;
        }
    if let Some(cap) = &rule.capture {
        let Some(m) = cap.re.exec(line, 0) else { return false };
        let value: &[u16] = cap.group.and_then(|g| jsre::cap(line, &m, g)).unwrap_or(&[]);
        if cap.reject.as_ref().is_some_and(|r| r.iter().any(|re| re.test(value))) {
            return false;
        }
        if shannon_entropy(value) < cap.min_entropy {
            return false;
        }
    }
    true
}

/// Node `path.basename` + the JS `extensionOf` rules.
fn extension_of(file: &str) -> Option<String> {
    let base = file.trim_end_matches('/');
    let base = base.rsplit('/').next().unwrap_or(base);
    let dot = base.rfind('.')?;
    if dot == 0 || dot + 1 == base.len() {
        return None;
    }
    Some(base[dot + 1..].to_lowercase())
}

// ── scanner ──────────────────────────────────────────────────────────────────

struct Finding {
    title: String,
    severity: &'static str,
    advice: String,
    line: usize,
}

fn rule_applies(rule: &Rule, mode: &str, ext: Option<&str>) -> bool {
    if !rule.targets.iter().any(|t| t == mode) {
        return false;
    }
    if mode == "code"
        && let Some(allowed) = &rule.ext {
            return ext.is_some_and(|e| allowed.iter().any(|a| a == e));
        }
    true
}

fn scan_text(text: &str, shell: bool, ext: Option<&str>, rules: &[Rule]) -> Vec<Finding> {
    if text.is_empty() {
        return vec![];
    }
    let t16 = u16s(text);
    if t16.len() > MAX_BYTES {
        return vec![];
    }
    // Both suppress regexes need the literal "warden-guard" (ASCII case-folded).
    let maybe_suppress = text.to_ascii_lowercase().contains("warden-guard");
    let suppress_file = Regex::new(r"warden-guard:\s*off", true);
    let suppress_line = Regex::new(r"warden-guard:\s*ignore|warden-guard-ignore", true);
    let (Ok(suppress_file), Ok(suppress_line)) = (suppress_file, suppress_line) else { return vec![] };
    if maybe_suppress && suppress_file.test(&t16) {
        return vec![];
    }
    if rules.is_empty() {
        return vec![];
    }
    let mut modes = vec![if shell { "shell" } else { "code" }];
    if let Some(e) = ext
        && is_shell_ext(e) && !modes.contains(&"shell") {
            modes.push("shell");
        }
    let active: Vec<&Rule> = rules.iter().filter(|r| modes.iter().any(|m| rule_applies(r, m, ext))).collect();
    if active.is_empty() {
        return vec![];
    }
    let hay = text.to_lowercase();
    let candidates: Vec<&Rule> = active
        .into_iter()
        .filter(|r| r.needle.as_ref().is_none_or(|ns| ns.iter().any(|n| hay.contains(n.as_str()))))
        .collect();
    if candidates.is_empty() {
        return vec![];
    }
    let lines: Vec<&[u16]> = t16.split(|&c| c == 10).take(MAX_LINES).collect();
    let mut findings = vec![];
    let mut seen: Vec<&str> = vec![];
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() || line.len() > MAX_LINE_CHARS {
            continue;
        }
        if maybe_suppress
            && (suppress_line.test(line) || (i > 0 && suppress_line.test(lines[i - 1]))) {
                continue;
            }
        for rule in &candidates {
            if seen.contains(&rule.id.as_str()) || !rule_matches_line(rule, line) {
                continue;
            }
            seen.push(&rule.id);
            findings.push(Finding { title: rule.title.clone(), severity: rule.severity, advice: rule.advice.clone(), line: i + 1 });
        }
        // JS compares a Set of ids with the rule count.
        if seen.len() == candidates.len() {
            break;
        }
    }
    findings.sort_by(|a, b| rank(a.severity).cmp(&rank(b.severity)).then(a.line.cmp(&b.line)));
    findings
}

// ── tool input → candidates ──────────────────────────────────────────────────

struct Candidate {
    label: String,
    text: String,
    shell: bool,
    ext: Option<String>,
    positional: bool,
}

fn str_field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.as_object().and_then(|o| o.get(k)).and_then(|x| x.as_str())
}

fn candidates_from(data: &Value) -> Vec<Candidate> {
    let mut out = vec![];
    let Some(obj) = data.as_object() else { return out };
    let tool = obj.get("tool_name").and_then(|t| t.as_str()).unwrap_or("");
    let input = match obj.get("tool_input") {
        Some(v) if js_truthy(v) => v.clone(),
        _ => Value::Object(Map::new()),
    };
    match tool {
        "Bash" => {
            let command = str_field(&input, "command").unwrap_or("");
            if !command.is_empty() {
                out.push(Candidate { label: "command".into(), text: command.into(), shell: true, ext: None, positional: true });
            }
        }
        "Write" => {
            let content = str_field(&input, "content").unwrap_or("");
            let file = str_field(&input, "file_path").unwrap_or("file");
            if !content.is_empty() {
                out.push(Candidate { label: file.into(), text: content.into(), shell: false, ext: extension_of(file), positional: true });
            }
        }
        "Edit" | "MultiEdit" => {
            let file = str_field(&input, "file_path").unwrap_or("file");
            let mut chunks: Vec<&str> = vec![];
            if let Some(s) = str_field(&input, "new_string") {
                chunks.push(s);
            }
            if let Some(edits) = input.as_object().and_then(|o| o.get("edits")).and_then(|e| e.as_array()) {
                for e in edits {
                    if let Some(s) = str_field(e, "new_string") {
                        chunks.push(s);
                    }
                }
            }
            let text = chunks.join("\n");
            if !text.is_empty() {
                out.push(Candidate { label: file.into(), text, shell: false, ext: extension_of(file), positional: false });
            }
        }
        _ => {}
    }
    out
}

fn format_advisory(label_: &str, findings: &[Finding], positional: bool) -> String {
    if findings.is_empty() {
        return String::new();
    }
    let where_ = if positional { "line" } else { "new line" };
    let mut lines = vec![format!(
        "[warden-guard] {} risky pattern{} in {}",
        findings.len(),
        if findings.len() == 1 { "" } else { "s" },
        label_
    )];
    for f in findings.iter().take(MAX_FINDINGS) {
        lines.push(format!("  {}  {} ({} {}) — {}", label(f.severity), f.title, where_, f.line, f.advice));
    }
    if findings.len() > MAX_FINDINGS {
        lines.push(format!("  ...and {} more", findings.len() - MAX_FINDINGS));
    }
    lines.push("  Advisory only, nothing blocked. Suppress with `warden-guard: ignore` on the line, or TONONE_GUARD=off.".into());
    lines.join("\n")
}

fn guard_disabled() -> bool {
    let v = std::env::var_os("TONONE_GUARD").map(|v| v.to_string_lossy().into_owned()).unwrap_or_default();
    matches!(jsre::js_trim(&v).to_lowercase().as_str(), "off" | "0" | "false" | "no")
}

fn run_cli(args: &[String]) -> bool {
    let Some(i) = args.iter().position(|a| a == "--scan") else { return false };
    let Some(target) = args.get(i + 1) else { return true };
    let Ok(bytes) = std::fs::read(target) else { return true };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let ext = extension_of(target);
    let shell = ext.as_deref().is_some_and(is_shell_ext);
    let rules = load_rules(&rules_path());
    let findings = scan_text(&text, shell, ext.as_deref(), &rules);
    let adv = format_advisory(target, &findings, true);
    if !adv.is_empty() {
        crate::event::emit(&format!("{adv}\n"), 0);
    }
    true
}

fn on_big_stack<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| {
        std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, f).ok().and_then(|h| h.join().ok())
    })
}

fn evaluate(data: &Value) -> Option<String> {
    let rules = load_rules(&rules_path());
    let mut blocks = vec![];
    for c in candidates_from(data) {
        let findings = scan_text(&c.text, c.shell, c.ext.as_deref(), &rules);
        let adv = format_advisory(&c.label, &findings, c.positional);
        if !adv.is_empty() {
            blocks.push(adv);
        }
    }
    (!blocks.is_empty()).then(|| blocks.join("\n"))
}

pub fn run(event: &Value) {
    if guard_disabled() {
        return;
    }
    let args: Vec<String> = std::env::args().skip(2).collect();
    if on_big_stack(|| run_cli(&args)).unwrap_or(true) {
        return;
    }
    // JS drops anything over 2 MB of raw stdin; the raw length is gone by now, so
    // measure the re-serialised event (same up to JSON whitespace/escapes).
    let raw = serde_json::to_string(event).unwrap_or_default();
    if raw.len() > MAX_BYTES && raw.encode_utf16().count() > MAX_BYTES {
        return;
    }
    let Some(Some(message)) = on_big_stack(|| evaluate(event)) else { return };
    eprintln!("{message}");
    let m = serde_json::to_string(&message).unwrap_or_default();
    let out = format!("{{\"systemMessage\":{m},\"hookSpecificOutput\":{{\"hookEventName\":\"PreToolUse\",\"additionalContext\":{m}}}}}\n");
    crate::event::emit(&out, 0);
}
