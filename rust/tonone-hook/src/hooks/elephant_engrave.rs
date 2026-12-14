//! Port of elephant/hooks/elephant-engrave.js (Stop).
//! Blocks session end once with an engrave prompt; on the second stop commits ELEPHANT.md.
//!
//! shortcut: the JS 3s stdin timer is not replicated (host closes stdin on Stop).
//! shortcut: literal `null` on stdin is JS exit 1 (TypeError); here Null is treated as `{}`
//! (exit 0) because event.rs cannot tell `null` from garbage. Both are non-blocking.

use super::elephant_recall::{js_space, js_truthy, json_str, local_stamp_now};
use crate::event::emit;
use serde_json::Value;
use std::process::{Command, Stdio};

const MARK: &str = "🐘 memory updated";

fn git_out(args: &[&str]) -> Option<String> {
    let o = Command::new("git")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn git_ok(args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn try_commit_memory() {
    let Some(status) = git_out(&["status", "--porcelain", "ELEPHANT.md"]) else { return };
    if status.trim_matches(js_space).is_empty() {
        return;
    }
    let Some(branch) = git_out(&["branch", "--show-current"]) else { return };
    let branch = branch.trim_matches(js_space);
    if !git_ok(&["add", "--", "ELEPHANT.md"]) || !git_ok(&["commit", "-m", "chore: engrave session memory"]) {
        return;
    }
    if !branch.is_empty() {
        // pull-rebase first; on failure abort the rebase and skip the push
        if !git_ok(&["pull", "--rebase", "origin", branch]) {
            let _ = git_ok(&["rebase", "--abort"]);
            return;
        }
        let _ = git_ok(&["push", "origin", branch]);
    }
}

/// `(transcript.match(/"type"\s*:\s*"assistant"/g) || []).length`
fn count_assistant(t: &str) -> usize {
    const KEY: &str = "\"type\"";
    const VAL: &str = "\"assistant\"";
    let (mut n, mut pos) = (0, 0);
    while let Some(off) = t[pos..].find(KEY) {
        let start = pos + off;
        let mut i = start + KEY.len();
        i += t[i..].len() - t[i..].trim_start_matches(js_space).len();
        if t[i..].starts_with(':') {
            i += 1;
            i += t[i..].len() - t[i..].trim_start_matches(js_space).len();
            if t[i..].starts_with(VAL) {
                n += 1;
                pos = i + VAL.len();
                continue;
            }
        }
        pos = start + 1;
        while !t.is_char_boundary(pos) {
            pos += 1;
        }
    }
    n
}

pub fn run(event: &Value) {
    let mut transcript = String::new();
    if let Some(Value::String(p)) = event.get("transcript_path")
        && !p.is_empty()
        && let Ok(b) = std::fs::read(p)
    {
        transcript = String::from_utf8_lossy(&b).into_owned();
    }

    if event.get("stop_hook_active").is_some_and(js_truthy) {
        if transcript.contains(MARK) {
            try_commit_memory();
        }
        return;
    }
    if count_assistant(&transcript) < 3 || transcript.contains(MARK) {
        return;
    }
    let msg = format!(
        "🐘 Engrave ({}) — session end or topic shift? YES: edit ELEPHANT.md, 2-5 caveman lines newest-last [!!]=critical, say \"🐘 memory updated\". NO: nothing.",
        local_stamp_now()
    );
    let m = json_str(&msg);
    emit(&format!("{{\"decision\":\"block\",\"reason\":{m},\"systemMessage\":{m}}}\n"), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_like_regex() {
        assert_eq!(count_assistant(r#"{"type":"assistant"} {"type" : "assistant"} "type"
:
"assistant""#), 3);
        assert_eq!(count_assistant(r#""type""type":"assistant""#), 1);
        assert_eq!(count_assistant(r#""type":"assistants""#), 0);
        assert_eq!(count_assistant(r#""type":"user""#), 0);
    }
}
