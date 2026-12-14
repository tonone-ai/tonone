//! Port of hooks/tonone-star-ask.js (SessionStart). Asks for a GitHub star once,
//! after ASK_AFTER distinct startup sessions. Always exits 0.

use super::statusline_setup::jsjson::{self, J};
use crate::{event::emit, host};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

const ASK_AFTER: usize = 5;
const REPO_URL: &str = "https://github.com/tonone-ai/tonone";

struct State {
    asked: bool,
    sessions: Vec<J>,
}

fn state_dir() -> PathBuf {
    match std::env::var_os("TONONE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => std::env::home_dir().unwrap_or_default().join(".config").join("tonone"),
    }
}

fn read_state(dir: &std::path::Path) -> State {
    let fresh = State { asked: false, sessions: Vec::new() };
    let Ok(b) = fs::read(dir.join("star-ask.json")) else { return fresh };
    match jsjson::parse(&String::from_utf8_lossy(&b)) {
        Some(s @ J::Obj(_)) => State {
            asked: s.get("asked") == Some(&J::Bool(true)),
            sessions: match s.get("sessions") {
                Some(J::Arr(a)) => a.clone(),
                _ => Vec::new(),
            },
        },
        _ => fresh,
    }
}

fn write_state(dir: &std::path::Path, st: &State) {
    let v = J::Obj(vec![
        ("asked".into(), J::Bool(st.asked)),
        ("sessions".into(), J::Arr(st.sessions.clone())),
    ]);
    if fs::create_dir_all(dir).is_ok() {
        let _ = fs::write(dir.join("star-ask.json"), jsjson::stringify(&v, false));
    }
}

/// Array.prototype.includes (SameValueZero) for JSON values; objects/arrays never match.
fn includes(list: &[J], id: &J) -> bool {
    list.iter().any(|s| match (s, id) {
        (J::Str(a), J::Str(b)) => a == b,
        (J::Num(a), J::Num(b)) => a == b,
        (J::Bool(a), J::Bool(b)) => a == b,
        _ => false,
    })
}

/// Next state, or None when nothing changes. Second field: ask now.
fn decide(before: &State, payload: &Value) -> (Option<State>, bool) {
    if std::env::var("TONONE_NO_STAR_ASK").as_deref() == Ok("1") || std::env::var_os("CI").is_some_and(|v| !v.is_empty()) {
        return (None, false);
    }
    if before.asked {
        return (None, false);
    }
    let Value::Object(p) = payload else { return (None, false) };
    let id = p.get("session_id").map(jsjson::from_value).unwrap_or(J::Null);
    if !jsjson::truthy(&id) {
        return (None, false);
    }
    // `source && source !== "startup"`
    if let Some(src) = p.get("source")
        && jsjson::truthy_value(src)
        && src.as_str() != Some("startup")
    {
        return (None, false);
    }
    if includes(&before.sessions, &id) {
        return (None, false);
    }
    // Array.prototype.concat spreads an array argument (JS quirk, replicated).
    let mut sessions = before.sessions.clone();
    match id {
        J::Arr(a) => sessions.extend(a),
        other => sessions.push(other),
    }
    if sessions.len() > ASK_AFTER {
        sessions.drain(..sessions.len() - ASK_AFTER);
    }
    if sessions.len() >= ASK_AFTER {
        (Some(State { asked: true, sessions: Vec::new() }), true)
    } else {
        (Some(State { asked: false, sessions }), false)
    }
}

pub fn run(event: &Value) {
    host::claude_only();
    let dir = state_dir();
    let before = read_state(&dir);
    let (next, ask) = decide(&before, event);
    if let Some(st) = next {
        write_state(&dir, &st);
    }
    if ask {
        let msg = format!(
            "tonone: {ASK_AFTER} sessions in. If the team has been useful, a GitHub star \
             helps other people find it: {REPO_URL}\n\
             (Shown once. TONONE_NO_STAR_ASK=1 turns it off.)"
        );
        emit(&format!("{{\"systemMessage\":{}}}", jsjson::quote(&msg)), 0);
    }
}
