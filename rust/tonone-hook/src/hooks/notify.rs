//! Port of hooks/tonone-notify.js (Stop + Notification).
//!
//! Behaviour change vs JS (by design): JS runs osascript and afplay with
//! spawnSync (blocks ~2.5s per turn end). Here both are spawned detached
//! (null stdio, own process group, never waited on) so the hook returns in ms.
//! stdout and exit code are unchanged; the JS 3s/5s kill timeouts are gone, and
//! the two commands start together instead of afplay after osascript.

use super::statusline_setup::jsjson::{self, J};
use crate::event::emit;
use serde_json::Value;
use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

const DEFAULT_SOUND: &str = "/System/Library/Sounds/Glass.aiff";

/// (sound, soundFile) after `{...DEFAULTS, ...raw.notify}`.
fn load_config() -> (J, J) {
    let mut cfg = (J::Bool(true), J::Str(DEFAULT_SOUND.into()));
    let path = std::env::home_dir().unwrap_or_default().join(".config").join("tonone").join("config.json");
    let Ok(b) = fs::read(path) else { return cfg };
    let Some(raw) = jsjson::parse(&String::from_utf8_lossy(&b)) else { return cfg };
    // Spreading a string/array adds index keys only: irrelevant here.
    if let Some(n @ J::Obj(_)) = raw.get("notify") {
        if let Some(v) = n.get("sound") {
            cfg.0 = v.clone();
        }
        if let Some(v) = n.get("soundFile") {
            cfg.1 = v.clone();
        }
    }
    cfg
}

fn escape_as(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// posix path.basename
fn basename(p: &str) -> &str {
    let t = p.trim_end_matches('/');
    t.rsplit('/').next().unwrap_or("")
}

/// `data.<key>` — only objects have own properties here (JS: undefined otherwise).
fn field<'a>(data: &'a Value, k: &str) -> Option<&'a Value> {
    data.get(k).filter(|_| data.is_object())
}

fn spawn_detached(prog: &str, args: &[&str]) {
    let _ = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
}

pub fn run(data: &Value) {
    // shortcut: unparseable stdin and literal `null` both arrive as Null; JS exits 0 for
    // the former and crashes (exit 1) on the latter. Exit 0 for both (event.rs can't tell).
    if data.is_null() {
        emit("", 0);
    }
    let event = match field(data, "hook_event_name").filter(|v| jsjson::truthy_value(v)) {
        Some(Value::String(s)) => s.as_str(),
        Some(_) => emit("", 0),
        None if field(data, "message").is_some_and(|m| !m.is_null()) => "Notification",
        None => "Stop",
    };
    if event != "Stop" && event != "Notification" {
        emit("", 0);
    }

    // data.cwd || data.workspace?.current_dir || ""
    let cwd = [field(data, "cwd"), field(data, "workspace").and_then(|w| field(w, "current_dir"))]
        .into_iter()
        .flatten()
        .find(|v| jsjson::truthy_value(v));
    let folder = match cwd {
        None => "",
        Some(Value::String(s)) => basename(s),
        Some(_) => emit("", 1), // path.basename(non-string) throws: uncaught, exit 1
    };

    let body = if event == "Stop" {
        "Done \u{2014} your turn".to_string()
    } else {
        match field(data, "message").filter(|v| jsjson::truthy_value(v)) {
            Some(m) => jsjson::js_string(&jsjson::from_value(m)),
            None => "Needs your attention".into(),
        }
    };

    let mut script = format!("display notification \"{}\" with title \"Claude Code\"", escape_as(&body));
    if !folder.is_empty() {
        script.push_str(&format!(" subtitle \"{}\"", escape_as(folder)));
    }
    // spawnSync throws (exit 1) on a NUL byte in any argument.
    if script.contains('\0') {
        emit("", 1);
    }
    let (sound, file) = load_config();
    spawn_detached("osascript", &["-e", &script]);
    if jsjson::truthy(&sound) && jsjson::truthy(&file) {
        let f = jsjson::js_string(&file);
        if f.contains('\0') {
            emit("", 1);
        }
        spawn_detached("afplay", &[&f]);
    }
    emit("", 0);
}
