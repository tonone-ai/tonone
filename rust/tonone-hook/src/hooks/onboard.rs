//! Port of hooks/tonone-onboard.js (SessionStart). Fires once after install:
//! writes ~/.config/tonone/onboarded and prints the banner. Exits 0.
//!
//! The roster recommendation lives in lib/signals/project-shape.js (T4 keeps it
//! JS). It only runs on the first session, so it is evaluated by a tiny `node`
//! child; any failure or the 2s budget means the banner prints without it. The
//! marker-exists path (every later session) never starts node.

use super::statusline_setup::jsjson::{self, J};
use crate::{event::emit, host};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const W: usize = 58;
const INNER: usize = W - 2;

/// Mirrors recommendation() + the .then body of the JS hook. Prints one JSON
/// sentinel-prefixed line (anything the project-shape module prints comes first
/// and is passed through, as in JS): null (no recommendation) | {"threw":true} | {"id":..,"lines":[..]|null}.
const WRAPPER: &str = r#"
(() => {
const path = require("path");
const out = (v) => process.stdout.write("\u0001TONONE\u0001" + JSON.stringify(v), () => process.exit(0));
let shape;
try { shape = require(path.join(process.argv[1], "lib", "signals", "project-shape.js")); }
catch { out(null); return; }
let settled = false;
const finish = (value) => {
  if (settled) return;
  settled = true;
  value = value || null;
  if (!value) return out(null);
  try {
    const id = value && value.rec ? value.rec.roster.id : null;
    const l = value && value.lines;
    out({ id: id || null, lines: Array.isArray(l) ? l.map(String) : (typeof l === "string" && l.length ? Array.from(l) : null) });
  } catch { out({ threw: true }); }
};
const timer = setTimeout(() => finish(null), 2000);
if (typeof timer.unref === "function") timer.unref();
try {
  Promise.resolve(shape.recommend(process.cwd(), { timeoutMs: 1750 }))
    .then((rec) => { clearTimeout(timer); finish({ rec, lines: shape.render(rec) }); })
    .catch(() => { clearTimeout(timer); finish(null); });
} catch { clearTimeout(timer); finish(null); }
})();
"#;

struct Shape {
    id: J,
    lines: Option<Vec<String>>,
    threw: bool,
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

const SENTINEL: &str = "\u{1}TONONE\u{1}";

/// (text the module printed itself, recommendation). Err(code): the node process ended
/// on its own without an answer (empty event loop, `process.exit` in the module), which
/// is exactly when the JS hook dies silently with that exit code: no marker, no banner.
fn recommendation(root: &Path) -> (String, Result<Option<Shape>, i32>) {
    let Ok(mut child) = Command::new("node")
        .arg("-e")
        .arg(WRAPPER)
        .arg(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return (String::new(), Ok(None));
    };
    let Some(mut so) = child.stdout.take() else { return (String::new(), Ok(None)) };
    let reader = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = so.read_to_end(&mut b);
        b
    });
    let start = Instant::now();
    let mut died = None;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                died = Some(st.code().unwrap_or(1));
                break;
            }
            Ok(None) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let out = String::from_utf8_lossy(&reader.join().unwrap_or_default()).into_owned();
    let (printed, json) = match out.rfind(SENTINEL) {
        Some(i) => (out[..i].to_string(), &out[i + SENTINEL.len()..]),
        None => return (out, died.map_or(Ok(None), Err)),
    };
    let Some(v) = jsjson::parse(json) else { return (printed, Ok(None)) };
    if v.get("threw").is_some() {
        return (printed, Ok(Some(Shape { id: J::Null, lines: None, threw: true })));
    }
    let lines = match v.get("lines") {
        Some(J::Arr(a)) => Some(a.iter().map(jsjson::js_string).collect()),
        _ => None,
    };
    (printed, Ok(Some(Shape { id: v.get("id").cloned().unwrap_or(J::Null), lines, threw: false })))
}

fn count_dir(dir: &Path, pred: impl Fn(&fs::DirEntry, &fs::FileType) -> bool) -> usize {
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    rd.flatten().filter(|e| e.file_type().is_ok_and(|t| pred(e, &t))).count()
}

fn inventory(root: &Path) -> String {
    let agents = count_dir(&root.join("agents"), |e, t| t.is_file() && e.file_name().to_string_lossy().ends_with(".md"));
    let skills = count_dir(&root.join("skills"), |_, t| t.is_dir());
    if agents == 0 || skills == 0 {
        return "A full team of agents and skills.".into();
    }
    format!("{agents} agents, {skills} skills. You need a handful:")
}

fn row(text: &str) -> String {
    let u: Vec<u16> = text.encode_utf16().collect();
    let clipped = if u.len() > INNER {
        let mut c = u[..INNER - 3].to_vec();
        c.extend("...".encode_utf16());
        c
    } else {
        u
    };
    let pad = INNER - clipped.len();
    format!("║ {}{} ║", String::from_utf16_lossy(&clipped), " ".repeat(pad))
}

fn banner(version: &str, inv: &str, shape_lines: Option<&[String]>) -> String {
    let bar = "═".repeat(W);
    let mut rows = vec![format!("╔{bar}╗"), row(&format!("tonone v{version} installed!")), format!("╠{bar}╣"), row(inv)];
    rows.push(row(""));
    match shape_lines {
        Some(l) if !l.is_empty() => {
            rows.extend(l.iter().map(|s| row(s)));
            rows.push(row(""));
            rows.push(row("Run /tonone-onboard to confirm or change it."));
        }
        _ => rows.push(row("Run /tonone-onboard to pick your roster.")),
    }
    rows.push(format!("╚{bar}╝"));
    rows.join("\n")
}

/// Date.prototype.toISOString for now (UTC, milliseconds).
fn iso_now() -> String {
    let d = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (secs, ms) = (d.as_secs() as i64, d.subsec_millis());
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn write_marker(dir: &Path, version: &J, roster: &J) {
    let v = J::Obj(vec![
        ("version".into(), version.clone()),
        ("ts".into(), J::Str(iso_now())),
        ("roster".into(), roster.clone()),
    ]);
    if fs::create_dir_all(dir).is_ok() {
        let _ = fs::write(dir.join("onboarded"), jsjson::stringify(&v, false));
    }
}

pub fn run(_event: &Value) {
    host::claude_only();
    let dir = home().join(".config").join("tonone");
    // existsSync: true for any existing path (dangling symlinks are false).
    if dir.join("onboarded").exists() {
        emit("", 0);
    }
    let root = super::statusline_setup::plugin_root_dir();
    let version = fs::read(root.join(".claude-plugin").join("plugin.json"))
        .ok()
        .and_then(|b| jsjson::parse(&String::from_utf8_lossy(&b)))
        .and_then(|j| j.get("version").filter(|v| jsjson::truthy(v)).cloned())
        .unwrap_or_else(|| J::Str("unknown".into()));

    let (printed, shape) = recommendation(&root);
    let shape = match shape {
        Ok(s) => s,
        Err(code) => emit(&printed, code),
    };
    let (roster, lines) = match &shape {
        Some(s) if !s.threw => (s.id.clone(), s.lines.as_deref()),
        _ => (J::Null, None),
    };
    write_marker(&dir, &version, &roster);
    let text = banner(&jsjson::js_string(&version), &inventory(&root), lines);
    emit(&format!("{printed}\n{text}\n\n"), 0);
}
