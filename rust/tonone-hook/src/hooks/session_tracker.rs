//! Port of hooks/tonone-session-tracker.js (PostToolUse, Skill).
//! Appends the tonone agent behind a skill (`spine-api` -> `spine`) to ./.claude/session-agents.
//! No stdout, always exit 0 (every JS failure is swallowed). Non-string `skill` values throw
//! inside the JS try block, so they are a silent no-op here too.

use super::elephant_recall::js_trim;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const AGENTS: &[&str] = &[
    "apex", "forge", "relay", "spine", "flux", "warden", "vigil", "prism", "cortex", "touch", "volt", "atlas",
    "lens", "proof", "pave", "helm", "echo", "lumen", "draft", "form", "crest", "pitch", "surge",
];

const SESSION_FILE: &str = ".claude/session-agents";

fn append_agent(agent: &str) -> std::io::Result<()> {
    let mut existing: Vec<String> = Vec::new();
    if let Ok(b) = fs::read(SESSION_FILE) {
        let content = String::from_utf8_lossy(&b).into_owned();
        let mut seen = HashSet::new();
        for l in js_trim(&content).split('\n').filter(|l| !l.is_empty()) {
            if seen.insert(l.to_string()) {
                existing.push(l.to_string());
            }
        }
    }
    if existing.iter().any(|l| l == agent) {
        return Ok(());
    }
    existing.push(agent.to_string());
    fs::create_dir_all(Path::new(SESSION_FILE).parent().unwrap_or(Path::new(".")))?;
    let tmp = format!("{SESSION_FILE}.tmp.{}", std::process::id());
    fs::write(&tmp, existing.join("\n") + "\n")?;
    fs::rename(&tmp, SESSION_FILE)
}

pub fn run(event: &Value) {
    if std::env::var("TONONE_PR_ATTRIBUTION").is_ok_and(|v| v == "0") {
        return;
    }
    if event.get("tool_name").and_then(Value::as_str) != Some("Skill") {
        return;
    }
    let Some(skill) = event.get("tool_input").and_then(|t| t.get("skill")).and_then(Value::as_str) else {
        return;
    };
    if skill.is_empty() || skill.contains(':') {
        return;
    }
    let base = skill.split('-').next().unwrap_or("");
    if !AGENTS.contains(&base) {
        return;
    }
    let _ = append_agent(base);
}
