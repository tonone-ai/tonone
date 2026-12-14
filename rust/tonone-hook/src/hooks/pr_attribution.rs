//! Port of hooks/tonone-pr-attribution.js (PostToolUse Bash): after `gh pr create`,
//! append agent credits to the PR description via `gh`. Never blocks, never prints.
//! JS quirks kept on purpose (see the report): a failed `gh pr view` yields an empty
//! body that is then written over the real PR description; agents are cleared even
//! when the footer already exists.

use super::warden_guard::jsre::{Regex, cap, js_to_string, js_trim, js_truthy, string_of, u16s};
use serde_json::Value;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SESSION_FILE: &str = ".claude/session-agents";
const TONONE_URL: &str = "https://second.tonone.ai";
const MAX_AGENTS: usize = 5;

fn title_case(s: &str) -> String {
    // JS: s.charAt(0).toUpperCase() + s.slice(1); charAt is one UTF-16 unit.
    let Some(first) = s.chars().next() else { return String::new() };
    if first.len_utf16() == 2 {
        return s.to_string();
    }
    format!("{}{}", first.to_uppercase(), &s[first.len_utf8()..])
}

fn format_attribution(agents: &[String]) -> String {
    if agents.is_empty() {
        return format!("*— [tonone]({TONONE_URL})*");
    }
    let mut sorted = agents.to_vec();
    // JS default sort compares UTF-16 code units.
    sorted.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let join = |v: &[String]| v.iter().map(|s| title_case(s)).collect::<Vec<_>>().join(" · ");
    let names = if sorted.len() <= MAX_AGENTS {
        join(&sorted)
    } else {
        format!("{} and {} more", join(&sorted[..MAX_AGENTS]), sorted.len() - MAX_AGENTS)
    };
    format!("*{names} — [tonone]({TONONE_URL})*")
}

fn read_agents() -> Vec<String> {
    let Ok(bytes) = std::fs::read(SESSION_FILE) else { return vec![] };
    let content = String::from_utf8_lossy(&bytes).into_owned();
    let mut out: Vec<String> = vec![];
    for l in js_trim(&content).split('\n') {
        if !l.is_empty() && !out.iter().any(|x| x == l) {
            out.push(l.to_string());
        }
    }
    out
}

fn clear_agents() {
    let _ = std::fs::write(SESSION_FILE, "");
}

/// Run `gh` with a timeout. None = could not spawn. Else (exit code if it exited, stdout so far).
fn gh(args: &[&str], ms: u64) -> Option<(Option<i32>, Vec<u8>)> {
    let mut child = Command::new("gh").args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.code(),
            Ok(None) if start.elapsed() > Duration::from_millis(ms) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(2)),
            Err(_) => break None,
        }
    };
    Some((code, reader.join().unwrap_or_default()))
}

fn get_pr_url(tool_output: Option<&Value>) -> Option<String> {
    let raw = match tool_output {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::Object(o)) => [o.get("output"), o.get("stdout")]
            .into_iter()
            .flatten()
            .find(|v| js_truthy(v))
            .map(js_to_string)
            .unwrap_or_default(),
        _ => String::new(),
    };
    let u = u16s(&raw);
    if let Ok(re) = Regex::new(r"https:\/\/github\.com\/[\w.\-]+\/[\w.\-]+\/pull\/\d+", false)
        && let Some(m) = re.exec(&u, 0) {
            return cap(&u, &m, 0).map(string_of);
        }
    let (code, out) = gh(&["pr", "view", "--json", "url", "-q", ".url"], 5000)?;
    if code != Some(0) {
        return None;
    }
    let url = js_trim(&String::from_utf8_lossy(&out));
    url.starts_with("http").then_some(url)
}

/// Err = a JS exception would have escaped (skips clearAgents).
fn append_attribution(pr_url: &str, line: &str) -> Result<(), ()> {
    let tmp = std::path::PathBuf::from(super::form_design_lint::tmpdir()).join(format!("tonone-pr-body-{}.md", std::process::id()));
    let view = gh(&["pr", "view", pr_url, "--json", "body", "-q", ".body"], 5000);
    let current = view.map(|(_, o)| js_trim(&String::from_utf8_lossy(&o))).unwrap_or_default();
    let result = if current.contains("tonone.ai") {
        Ok(())
    } else {
        let body = format!("{current}\n\n---\n{line}");
        match std::fs::write(&tmp, body) {
            Ok(()) => {
                let _ = gh(&["pr", "edit", pr_url, "--body-file", &tmp.to_string_lossy()], 10000);
                Ok(())
            }
            Err(_) => Err(()),
        }
    };
    let _ = std::fs::remove_file(&tmp);
    result
}

pub fn run(event: &Value) {
    if std::env::var("TONONE_PR_ATTRIBUTION").is_ok_and(|v| v == "0") {
        return;
    }
    let Some(data) = event.as_object() else { return };
    if data.get("tool_name").and_then(|t| t.as_str()) != Some("Bash") {
        return;
    }
    let command = match data.get("tool_input").and_then(|t| t.as_object()).and_then(|o| o.get("command")) {
        Some(c) if js_truthy(c) => js_to_string(c),
        _ => String::new(),
    };
    let matched = Regex::new(r"\bgh\s+pr\s+create\b", false).is_ok_and(|re| re.test(&u16s(&command)));
    if !matched {
        return;
    }
    let line = format_attribution(&read_agents());
    let out = [data.get("tool_response"), data.get("tool_output")].into_iter().flatten().find(|v| js_truthy(v));
    let Some(url) = get_pr_url(out) else { return };
    if append_attribution(&url, &line).is_ok() {
        clear_agents();
    }
}
